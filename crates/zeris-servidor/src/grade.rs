//! Grade de ocorrências nível 1 (F2, fatia 1; ADR 0010): lista por competência, linha a linha
//! com conflito por campo, prévia dos dias, sugestão de pessoa (quem estava escalado primeiro),
//! colar linhas como lote (tudo ou nada, `lote_id`), desfazer de um nível, anexo na linha e os
//! anexos dos atestados do mês em ZIP.
//!
//! Nada é calculado: o impacto é a competência e a quantidade de dias ou plantões (F3).

use std::collections::HashSet;
use std::io::{Read, Write};

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::Date;
use zeris_dominio::ficha::{EfeitoOcorrencia, ModalidadeExtra};
use zeris_dominio::{ClasseSensibilidade, Competencia, TipoVinculo, formatar_data, ler_data};

use crate::auditoria::EmLote;
use crate::blobs::{ArmazemBlobs, BlobGravado};
use crate::documentos::{
    self, AlvoLigacao, Gravacao, NovaLigacao, NovoArquivo, OrigemDocumento, RefDuplicata,
};
use crate::erro::Erro;
use crate::escala;
use crate::exportacao::{Tabela, neutralizar};
use crate::ficha::{auditar, classe_bd};
use crate::ocorrencias::{
    self, AvisoOcorrencia, DadosOcorrencia, Impacto, OcorrenciaGravada, RefOcorrencia, SituacaoPagamento,
};
use crate::pessoas::{self, NovaPessoa, Visibilidade, normalizar_busca, opcional};
use crate::relogio;

/// [HIPÓTESE] tamanho padrão e máximo da página da grade.
pub const POR_PAGINA_PADRAO: u32 = 200;
pub const POR_PAGINA_MAXIMO: u32 = 500;
/// [HIPÓTESE] máximo de linhas coladas de uma vez.
pub const MAX_LINHAS_COLADAS: usize = 200;
/// [HIPÓTESE] máximo de pessoas sugeridas.
const MAX_SUGESTOES: usize = 10;

const CATEGORIA_FERIAS: &str = "01a25104-d18b-700b-800b-00000000000b";
const CATEGORIA_AFASTAMENTO: &str = "01a25104-d18c-700c-800c-00000000000c";
const CATEGORIA_OUTROS: &str = "01a25104-d18e-700e-800e-00000000000e";

// =============================================================================================
// Lista
// =============================================================================================

/// Filtros da grade. Listas separadas por vírgula.
#[derive(Debug, Clone, Default, Deserialize, Serialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct FiltroGrade {
    /// `YYYY-MM`: ocorrências cujo período se sobrepõe ao mês.
    pub competencia: String,
    /// Ids de tipo, separados por vírgula.
    #[serde(default)]
    pub tipo: Option<String>,
    /// Efeitos, separados por vírgula (ex.: `atestado`).
    #[serde(default)]
    pub efeito: Option<String>,
    /// Ids de equipe, separados por vírgula (a equipe do vínculo no início da ocorrência).
    #[serde(default)]
    pub equipe: Option<String>,
    /// `manual`, `importacao` ou `marqponto`.
    #[serde(default)]
    pub origem: Option<String>,
    /// Id da pessoa (Perfil › Ocorrências).
    #[serde(default)]
    pub pessoa: Option<String>,
    /// Só atestados sem documento ligado ("Atestados do mês").
    #[serde(default)]
    pub sem_anexo: Option<bool>,
    #[serde(default)]
    pub pagina: Option<u32>,
    #[serde(default)]
    pub por_pagina: Option<u32>,
}

/// Dados do extra como a grade mostra. Valores só para quem vê remuneração.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ExtraVista {
    pub modalidade: ModalidadeExtra,
    pub modalidade_rotulo: String,
    pub valor_centavos: Option<i64>,
    pub percentual: Option<i64>,
    /// Padrão do parâmetro na data.
    pub padrao: Option<i64>,
    pub valor_motivo: Option<String>,
    pub fornecedor_id: Option<String>,
    pub fornecedor_nome: Option<String>,
    pub pagamento: Option<SituacaoPagamento>,
    pub pago_em: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LinhaGrade {
    pub id: String,
    pub pessoa_id: Option<String>,
    pub pessoa_nome: Option<String>,
    pub vinculo_id: Option<String>,
    pub matricula: Option<i64>,
    /// Equipe do vínculo no início da ocorrência.
    pub equipe_codigo: Option<String>,
    /// Nulo quando o papel não vê a classe do tipo.
    pub tipo_id: Option<String>,
    /// "Ausência" quando o papel não vê a classe do tipo.
    pub tipo_nome: String,
    pub efeito: EfeitoOcorrencia,
    pub completa: bool,
    pub inicio: String,
    pub fim: Option<String>,
    pub minutos: Option<i64>,
    pub observacao: Option<String>,
    pub origem: String,
    pub cobre: Option<RefOcorrencia>,
    pub extra: Option<ExtraVista>,
    /// Importada (`origem = importacao`): de qual importação e linha do arquivo.
    pub importacao: Option<ImportacaoRef>,
    /// Troca de plantão: quem assumiu o dia e a outra perna, se houver.
    pub troca: Option<TrocaVista>,
    /// Documentos ligados (📎).
    pub anexos: i64,
    /// Atestado sem documento: pendência leve.
    pub sem_anexo: bool,
    pub impacto: Impacto,
    pub avisos: Vec<AvisoOcorrencia>,
    /// Os dados editáveis, como lidos: mande de volta em `anterior` na edição (conflito por campo).
    /// Nulo na vista reduzida.
    pub dados: Option<DadosOcorrencia>,
    pub versao: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct TrocaVista {
    pub substituto_pessoa_id: String,
    pub substituto_nome: String,
    pub par_ocorrencia_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ImportacaoRef {
    pub importacao_id: String,
    /// Linha no arquivo (1 = primeira).
    pub linha: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PaginaGrade {
    pub competencia: String,
    pub itens: Vec<LinhaGrade>,
    pub total: i64,
    pub pagina: u32,
    pub por_pagina: u32,
    /// Competência já aprovada: lançar é aceito, e a F3 trata a deriva. Hoje sempre `false`
    /// (o fechamento ainda não existe).
    pub competencia_fechada: bool,
}

fn lista_virgula(s: Option<&str>) -> Option<Vec<String>> {
    let v: Vec<String> = s?.split(',').map(str::trim).filter(|x| !x.is_empty()).map(str::to_string).collect();
    (!v.is_empty()).then_some(v)
}

fn competencia(s: &str) -> Result<Competencia, Erro> {
    s.parse::<Competencia>().map_err(|_| Erro::Invalido("competência inválida (use AAAA-MM)".into()))
}

pub fn listar(conn: &Connection, vis: Visibilidade, f: &FiltroGrade) -> Result<PaginaGrade, Erro> {
    let c = competencia(&f.competencia)?;
    let ini = formatar_data(c.primeiro_dia());
    let fim = formatar_data(c.fim_exclusivo().previous_day().unwrap_or(c.primeiro_dia()));
    let tipos = lista_virgula(f.tipo.as_deref());
    let efeitos = lista_virgula(f.efeito.as_deref());
    if let Some(e) = &efeitos
        && let Some(x) = e.iter().find(|x| EfeitoOcorrencia::de_codigo(x).is_none())
    {
        return Err(Erro::Invalido(format!("efeito desconhecido: {x}")));
    }
    let equipes = lista_virgula(f.equipe.as_deref());
    let sem_anexo = f.sem_anexo.unwrap_or(false);
    // Filtrar por um tipo que o papel não vê revelaria a classe das ausências.
    if tipos.is_some() || efeitos.is_some() || sem_anexo {
        for t in ocorrencias::listar_tipos(conn)? {
            let casa = tipos.as_ref().is_some_and(|l| l.contains(&t.id))
                || efeitos.as_ref().is_some_and(|l| l.iter().any(|e| e == t.efeito.codigo()))
                || (sem_anexo && t.efeito == EfeitoOcorrencia::Atestado);
            if casa && !vis.ve(t.classe_sensibilidade) {
                return Err(Erro::Proibido);
            }
        }
    }
    let por_pagina = f.por_pagina.unwrap_or(POR_PAGINA_PADRAO).clamp(1, POR_PAGINA_MAXIMO);
    let pagina = f.pagina.unwrap_or(1).max(1);
    let filtro = format!(
        "FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
         LEFT JOIN vinculo v ON v.id = o.vinculo_id
         LEFT JOIN pessoa p ON p.id = v.pessoa_id
         LEFT JOIN fornecedor f ON f.id = o.fornecedor_id
         WHERE o.excluida_em IS NULL AND o.inicio <= ?2 AND {fim} >= ?1
           AND (?3 IS NULL OR o.tipo_id IN (SELECT value FROM json_each(?3)))
           AND (?4 IS NULL OR t.efeito IN (SELECT value FROM json_each(?4)))
           AND (?5 IS NULL OR EXISTS (SELECT 1 FROM vinculo_escala e WHERE e.vinculo_id = o.vinculo_id
                  AND e.equipe_id IN (SELECT value FROM json_each(?5))
                  AND e.inicio <= o.inicio AND (e.fim IS NULL OR e.fim > o.inicio)))
           AND (?6 IS NULL OR o.origem = ?6)
           AND (?7 IS NULL OR v.pessoa_id = ?7)
           AND (?8 = 0 OR (t.efeito = 'atestado' AND NOT EXISTS (
                  SELECT 1 FROM documento_ligacao l JOIN documento d ON d.id = l.documento_id
                  WHERE l.alvo_tipo = 'ocorrencia' AND l.alvo_id = o.id AND d.estado = 'ativo')))",
        fim = ocorrencias::FIM_EFETIVO_SQL
    );
    let j = |v: &Option<Vec<String>>| v.as_ref().map(|l| json!(l).to_string());
    let (pt, pe, pq) = (j(&tipos), j(&efeitos), j(&equipes));
    let total: i64 = conn.query_row(
        &format!("SELECT count(*) {filtro}"),
        params![ini, fim, pt, pe, pq, f.origem, f.pessoa, sem_anexo],
        |r| r.get(0),
    )?;
    let ids: Vec<String> = conn
        .prepare(&format!(
            "SELECT o.id {filtro} ORDER BY o.inicio, coalesce(p.nome, f.nome) COLLATE NOCASE, o.registrado_em
             LIMIT ?9 OFFSET ?10"
        ))?
        .query_map(
            params![
                ini,
                fim,
                pt,
                pe,
                pq,
                f.origem,
                f.pessoa,
                sem_anexo,
                por_pagina,
                (pagina - 1) * por_pagina
            ],
            |r| r.get(0),
        )?
        .collect::<Result<_, _>>()?;
    let itens = ids.iter().map(|id| linha(conn, vis, id)).collect::<Result<_, _>>()?;
    Ok(PaginaGrade {
        competencia: c.to_string(),
        itens,
        total,
        pagina,
        por_pagina,
        competencia_fechada: false,
    })
}

/// Todas as linhas da competência (todas as páginas) para exportar, em CSV ou XLSX, com fórmulas neutralizadas.
/// Sem valores (extra, VA, VT): só o que a grade mostra. Quem não vê a classe do tipo recebe "Ausência".
///
/// `quem`: recorte por situação das pessoas, como a tela (ids das pessoas que ficam; sem pessoa = externo avulso,
/// que só entra com `externos`).
pub fn tabela_exportacao(
    conn: &Connection,
    vis: Visibilidade,
    f: &FiltroGrade,
    quem: Option<(&HashSet<String>, bool)>,
) -> Result<Tabela, Erro> {
    let br = |d: &str| ler_data(d).map(zeris_dominio::vigencia::br).unwrap_or_else(|_| d.to_string());
    let titulos = [
        "Matrícula",
        "Pessoa",
        "Plantão",
        "Tipo",
        "Início",
        "Fim",
        "Dias ou plantões",
        "Origem",
        "Anexos",
        "Observação",
    ]
    .map(String::from)
    .to_vec();
    let mut linhas = Vec::new();
    let mut pagina = 1;
    loop {
        let p = listar(
            conn,
            vis,
            &FiltroGrade { pagina: Some(pagina), por_pagina: Some(POR_PAGINA_MAXIMO), ..f.clone() },
        )?;
        let vazia = p.itens.is_empty();
        for l in p.itens {
            if let Some((ids, externos)) = quem
                && !l.pessoa_id.as_ref().map_or(externos, |id| ids.contains(id))
            {
                continue;
            }
            let origem = match l.origem.as_str() {
                "manual" => "Lançada no ZERIS",
                "importacao" => "Importada",
                outra => outra,
            };
            let c = [
                l.matricula.map(|m| m.to_string()).unwrap_or_default(),
                l.pessoa_nome
                    .or_else(|| l.extra.as_ref().and_then(|e| e.fornecedor_nome.clone()))
                    .unwrap_or_default(),
                l.equipe_codigo.unwrap_or_default(),
                l.tipo_nome,
                br(&l.inicio),
                l.fim.as_deref().map(br).unwrap_or_default(),
                l.impacto.resumo,
                origem.to_string(),
                if l.sem_anexo { "sem anexo".to_string() } else { l.anexos.to_string() },
                l.observacao.unwrap_or_default(),
            ];
            linhas.push(c.iter().map(|s| neutralizar(s)).collect());
        }
        if vazia || i64::from(pagina) * i64::from(POR_PAGINA_MAXIMO) >= p.total {
            break;
        }
        pagina += 1;
    }
    Ok(Tabela { titulos, linhas })
}

/// Uma linha da grade.
pub fn linha(conn: &Connection, vis: Visibilidade, id: &str) -> Result<LinhaGrade, Erro> {
    let (versao, o) = ocorrencias::atual(conn, id)?;
    type Bruto = (
        Option<String>,
        Option<String>,
        Option<i64>,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    );
    let b: Bruto = conn.query_row(
        "SELECT v.pessoa_id, p.nome, v.matricula, t.nome, t.classe_sensibilidade, o.origem, o.vinculo_id,
                (SELECT q.codigo FROM vinculo_escala e JOIN equipe q ON q.id = e.equipe_id
                 WHERE e.vinculo_id = o.vinculo_id AND e.inicio <= o.inicio AND (e.fim IS NULL OR e.fim > o.inicio)
                 LIMIT 1),
                f.nome
         FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
         LEFT JOIN vinculo v ON v.id = o.vinculo_id LEFT JOIN pessoa p ON p.id = v.pessoa_id
         LEFT JOIN fornecedor f ON f.id = o.fornecedor_id
         WHERE o.id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?)),
    )?;
    let (
        pessoa_id,
        pessoa_nome,
        matricula,
        tipo_nome,
        classe,
        origem,
        vinculo_id,
        equipe_codigo,
        fornecedor_nome,
    ) = b;
    let completa = vis.ve(classe_bd(&classe)?);
    let dados = o.dados();
    let anexos: i64 = conn.query_row(
        "SELECT count(*) FROM documento_ligacao l JOIN documento d ON d.id = l.documento_id
         WHERE l.alvo_tipo = 'ocorrencia' AND l.alvo_id = ?1 AND d.estado = 'ativo'",
        [id],
        |r| r.get(0),
    )?;
    let imp = ocorrencias::impacto(ocorrencias::dias_gravados(conn, id)?, false);
    let (imp, avisos) = if completa {
        let (_, sem_escala) = ocorrencias::calcular_dias(conn, &o)?;
        let imp = Impacto { sem_escala, ..imp };
        let dup = ocorrencias::duplicatas(conn, &o, Some(id))?;
        let av = ocorrencias::avisos(conn, &o, &imp, &dup)?;
        (imp, av)
    } else {
        (imp, Vec::new())
    };
    let cobre = match (&dados.cobre_ocorrencia_id, completa) {
        (Some(c), true) => conn
            .query_row(
                "SELECT o.id, t.nome, o.inicio, o.fim FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
                 WHERE o.id = ?1",
                [c],
                |r| Ok(RefOcorrencia { id: r.get(0)?, tipo_nome: r.get(1)?, inicio: r.get(2)?, fim: r.get(3)? }),
            )
            .optional()?,
        _ => None,
    };
    let extra = o.extra().filter(|_| completa).map(|e| {
        let ve = vis.remuneracao;
        ExtraVista {
            modalidade: e.modalidade,
            modalidade_rotulo: e.modalidade.rotulo().to_string(),
            valor_centavos: e.valor_centavos.filter(|_| ve),
            percentual: e.percentual.filter(|_| ve),
            padrao: e.padrao.filter(|_| ve),
            valor_motivo: e.valor_motivo.clone().filter(|_| ve),
            fornecedor_id: dados.extra.as_ref().and_then(|x| x.fornecedor_id.clone()),
            fornecedor_nome: fornecedor_nome.clone(),
            pagamento: e.pagamento,
            pago_em: e.pago_em.clone(),
        }
    });
    let importacao = if completa {
        conn.query_row(
            "SELECT lote_id, linha FROM ocorrencia_importada WHERE ocorrencia_id = ?1",
            [id],
            |r| Ok(ImportacaoRef { importacao_id: r.get(0)?, linha: r.get(1)? }),
        )
        .optional()?
    } else {
        None
    };
    let troca = conn
        .query_row(
            "SELECT p.id, p.nome, x.par_ocorrencia_id FROM ocorrencia_troca x
             JOIN vinculo v ON v.id = x.substituto_vinculo_id JOIN pessoa p ON p.id = v.pessoa_id
             WHERE x.ocorrencia_id = ?1",
            [id],
            |r| {
                Ok(TrocaVista {
                    substituto_pessoa_id: r.get(0)?,
                    substituto_nome: r.get(1)?,
                    par_ocorrencia_id: r.get(2)?,
                })
            },
        )
        .optional()?;
    let efeito = o.efeito();
    Ok(LinhaGrade {
        id: id.to_string(),
        pessoa_id,
        pessoa_nome: pessoa_nome.or_else(|| fornecedor_nome.map(|f| format!("{f} (terceirizado)"))),
        vinculo_id,
        matricula,
        equipe_codigo,
        tipo_id: completa.then(|| dados.tipo_id.clone()),
        tipo_nome: if completa { tipo_nome } else { "Ausência".into() },
        efeito: if completa { efeito } else { EfeitoOcorrencia::Afastamento },
        completa,
        inicio: dados.inicio.clone(),
        fim: dados.fim.clone(),
        minutos: dados.minutos.filter(|_| completa),
        observacao: dados.observacao.clone().filter(|_| completa),
        origem,
        cobre,
        extra,
        importacao,
        troca,
        anexos: if completa { anexos } else { 0 },
        sem_anexo: completa && efeito == EfeitoOcorrencia::Atestado && anexos == 0,
        impacto: imp,
        avisos,
        // Sem remuneração, os valores não voltam (e a edição mantém os gravados).
        dados: completa.then(|| {
            let mut d = dados.clone();
            if !vis.remuneracao
                && let Some(x) = d.extra.as_mut()
            {
                x.valor_centavos = None;
                x.percentual = None;
            }
            d
        }),
        versao,
    })
}

// =============================================================================================
// Criar, editar, excluir, desfazer
// =============================================================================================

/// Pessoa externa nova, criada junto com o extra (D31). Telefone e PIX podem ficar para depois,
/// mas sem eles o extra não se paga (D52).
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovoExterno {
    pub nome: String,
    #[serde(default)]
    pub telefone: Option<String>,
    /// Chave PIX (o externo recebe por PIX).
    #[serde(default)]
    pub pix_chave: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovaLinha {
    #[serde(flatten)]
    pub dados: DadosOcorrencia,
    /// Extra externo com pessoa nova: cria a pessoa e o vínculo `externo_extra` na mesma
    /// transação (sem `pessoa_id`).
    #[serde(default)]
    pub externo_novo: Option<NovoExterno>,
}

pub fn criar_linha(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    n: &NovaLinha,
) -> Result<OcorrenciaGravada, Erro> {
    let mut d = n.dados.clone();
    if let Some(x) = &n.externo_novo {
        if d.pessoa_id.is_some() {
            return Err(Erro::Invalido("pessoa existente ou externo novo, não os dois".into()));
        }
        let modalidade = d.extra.as_ref().map(|e| e.modalidade);
        if !matches!(modalidade, Some(ModalidadeExtra::ExternoConhecido | ModalidadeExtra::ExternoEmergencia))
        {
            return Err(Erro::Invalido("pessoa externa nova só em extra externo".into()));
        }
        let nova: NovaPessoa = serde_json::from_value(json!({
            "nome": x.nome, "telefone": x.telefone, "pix_chave": x.pix_chave,
            "tipo": TipoVinculo::ExternoExtra,
        }))
        .map_err(|e| Erro::interno(e.to_string()))?;
        let criado = pessoas::criar(tx, usuario_id, &nova, "ui")?;
        d.pessoa_id = Some(criado.id);
    }
    ocorrencias::criar_ocorrencia(tx, usuario_id, vis, None, &d)
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct PedidoPreviaOcorrencia {
    pub dados: DadosOcorrencia,
    /// Na edição: a própria ocorrência (não conta como duplicata).
    #[serde(default)]
    pub ocorrencia_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PreviaOcorrencia {
    pub impacto: Impacto,
    pub avisos: Vec<AvisoOcorrencia>,
    pub duplicatas: Vec<RefOcorrencia>,
}

pub fn previa(
    conn: &Connection,
    vis: Visibilidade,
    p: &PedidoPreviaOcorrencia,
) -> Result<PreviaOcorrencia, Erro> {
    let (impacto, avisos, duplicatas) = ocorrencias::previa(conn, vis, &p.dados, p.ocorrencia_id.as_deref())?;
    Ok(PreviaOcorrencia { impacto, avisos, duplicatas })
}

/// O que o desfazer fez.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AcaoDesfeita {
    /// A criação foi desfeita: a linha saiu (exclusão lógica).
    Criacao,
    /// A edição foi desfeita: voltaram os dados anteriores.
    Edicao,
    /// A exclusão foi desfeita: a linha voltou.
    Exclusao,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Desfeita {
    pub id: String,
    pub desfeita: AcaoDesfeita,
    /// A linha como ficou; nula quando saiu.
    pub linha: Option<LinhaGrade>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Excluida {
    pub id: String,
}

/// Desfazer de um nível (ADR 0010): só a última ação na linha, e só de quem a fez. Desfazer de
/// novo é recusado.
/// Última linha de auditoria da ocorrência: `(ação, usuário, antes, depois)`.
type UltimaAcao = (String, Option<String>, Option<String>, Option<String>);

pub fn desfazer(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
) -> Result<Desfeita, Erro> {
    let ultima: Option<UltimaAcao> = tx
        .query_row(
            "SELECT acao, usuario_id, antes, depois FROM auditoria WHERE entidade = 'ocorrencia' AND entidade_id = ?1
             ORDER BY seq DESC LIMIT 1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let (acao, autor, antes, depois) = ultima.ok_or(Erro::NaoEncontrado)?;
    let j = |s: Option<String>| s.and_then(|s| serde_json::from_str::<Value>(&s).ok()).unwrap_or(Value::Null);
    let (antes, depois) = (j(antes), j(depois));
    let nada = |m: &str| Erro::ConflitoCodigo { codigo: "nada_a_desfazer", mensagem: m.to_string() };
    if depois["operacao"] == "desfazer" {
        return Err(nada("a última ação nesta linha já foi um desfazer (só um nível)"));
    }
    if autor.as_deref() != Some(usuario_id) {
        return Err(nada("a última ação nesta linha foi de outra pessoa"));
    }
    let desfeita = match acao.as_str() {
        "criacao" => {
            ocorrencias::excluir_em(tx, usuario_id, vis, id, Some("desfazer"))?;
            AcaoDesfeita::Criacao
        }
        "exclusao_logica" => {
            ocorrencias::restaurar(tx, usuario_id, vis, id)?;
            AcaoDesfeita::Exclusao
        }
        "correcao" => {
            let mut d: DadosOcorrencia = serde_json::from_value(antes["dados"].clone())
                .map_err(|_| nada("esta edição é anterior à grade e não pode ser desfeita aqui"))?;
            d.versao = Some(depois["versao"].as_i64().unwrap_or(0));
            ocorrencias::alterar_em(tx, usuario_id, vis, id, &d, Some("desfazer")).map_err(|e| match e {
                Erro::ConflitoCodigo { codigo: "registro_alterado", .. } => {
                    nada("a linha mudou depois da sua edição; recarregue")
                }
                e => e,
            })?;
            AcaoDesfeita::Edicao
        }
        _ => return Err(nada("não há o que desfazer")),
    };
    let linha = match desfeita {
        AcaoDesfeita::Criacao => None,
        _ => Some(linha(tx, vis, id)?),
    };
    Ok(Desfeita { id: id.to_string(), desfeita, linha })
}

// =============================================================================================
// Sugestão de pessoa
// =============================================================================================

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PedidoSugestao {
    /// Parte do nome, apelido ou nome social (sem acento). Vazio = só quem estava escalado.
    #[serde(default)]
    pub texto: Option<String>,
    /// Data da ocorrência (`YYYY-MM-DD`); padrão: hoje.
    #[serde(default)]
    pub data: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PessoaSugerida {
    pub pessoa_id: String,
    pub nome: String,
    pub apelido: Option<String>,
    pub vinculo_id: String,
    pub tipo_vinculo: TipoVinculo,
    pub matricula: Option<i64>,
    pub equipe_codigo: Option<String>,
    /// Trabalhava na data pela escala.
    pub escalado: bool,
}

struct Candidata {
    s: PessoaSugerida,
    busca: String,
    exatos: Vec<String>,
}

/// Pessoas com vínculo na data (ativo, ou externo aberto), com o que serve para buscar.
fn candidatas(conn: &Connection, dia: Date) -> Result<Vec<Candidata>, Erro> {
    let d = formatar_data(dia);
    let mut stmt = conn.prepare_cached(
        "SELECT p.id, p.nome, p.apelido, p.nome_social, p.nome_busca, v.id, v.tipo, v.matricula,
                (SELECT q.codigo FROM vinculo_escala e JOIN equipe q ON q.id = e.equipe_id
                 WHERE e.vinculo_id = v.id AND e.inicio <= ?1 AND (e.fim IS NULL OR e.fim > ?1) LIMIT 1)
         FROM pessoa p JOIN vinculo v ON v.pessoa_id = p.id
         WHERE p.mesclada_em IS NULL AND (
             (v.tipo <> 'externo_extra' AND coalesce(v.inicio, '') <= ?1 AND (v.encerramento IS NULL OR v.encerramento >= ?1)
              AND (v.encerramento_desconhecido = 0 OR v.ultima_informacao >= ?1))
             OR (v.tipo = 'externo_extra' AND v.encerramento IS NULL AND v.encerramento_desconhecido = 0
                 AND (v.inicio IS NULL OR v.inicio <= ?1)))
         ORDER BY p.nome COLLATE NOCASE, v.inicio DESC",
    )?;
    type Bruto =
        (String, String, Option<String>, Option<String>, String, String, String, Option<i64>, Option<String>);
    let brutos: Vec<Bruto> = stmt
        .query_map([&d], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut vistas = HashSet::new();
    let unicos: Vec<&Bruto> = brutos.iter().filter(|b| vistas.insert(b.0.as_str())).collect();
    let ids: Vec<&str> = unicos.iter().map(|b| b.5.as_str()).collect();
    let escalados = escala::vinculos_com_dia_de_trabalho(conn, &ids, dia)?;
    let mut saida = Vec::new();
    for (pid, nome, apelido, social, busca, vid, tipo, matricula, equipe) in unicos.into_iter().cloned() {
        let escalado = escalados.contains(&vid);
        let exatos = [Some(nome.as_str()), apelido.as_deref(), social.as_deref()]
            .into_iter()
            .flatten()
            .map(normalizar_busca)
            .collect();
        saida.push(Candidata {
            s: PessoaSugerida {
                pessoa_id: pid,
                nome,
                apelido,
                vinculo_id: vid,
                tipo_vinculo: tipo.parse().map_err(|_| Erro::interno(format!("tipo de vínculo: {tipo}")))?,
                matricula,
                equipe_codigo: equipe,
                escalado,
            },
            busca,
            exatos,
        });
    }
    Ok(saida)
}

fn ordenar(mut v: Vec<PessoaSugerida>) -> Vec<PessoaSugerida> {
    v.sort_by(|a, b| {
        b.escalado.cmp(&a.escalado).then_with(|| a.nome.to_lowercase().cmp(&b.nome.to_lowercase()))
    });
    v.truncate(MAX_SUGESTOES);
    v
}

fn casa_tokens(c: &Candidata, tokens: &[String]) -> bool {
    tokens.iter().all(|t| c.busca.contains(t.as_str()))
}

pub fn sugestoes(conn: &Connection, p: &PedidoSugestao) -> Result<Vec<PessoaSugerida>, Erro> {
    let dia = match p.data.as_deref() {
        Some(d) => pessoas::data_obrigatoria(d, "data")?,
        None => relogio::hoje(),
    };
    let texto = normalizar_busca(p.texto.as_deref().unwrap_or("").trim());
    let tokens: Vec<String> = texto.split_whitespace().map(str::to_string).collect();
    let todas = candidatas(conn, dia)?;
    let escolhidas: Vec<PessoaSugerida> = if tokens.is_empty() {
        todas.into_iter().filter(|c| c.s.escalado).map(|c| c.s).collect()
    } else {
        todas.into_iter().filter(|c| casa_tokens(c, &tokens)).map(|c| c.s).collect()
    };
    Ok(ordenar(escolhidas))
}

// =============================================================================================
// Colar linhas
// =============================================================================================

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct LinhaColada {
    /// Nome, apelido ou nome social, como veio da planilha.
    pub pessoa: String,
    /// Nome ou atalho do tipo (ou o id).
    pub tipo: String,
    /// `YYYY-MM-DD`, `DD/MM/AAAA` ou `DD/MM` (ano do pedido, ou o atual).
    pub inicio: String,
    #[serde(default)]
    pub fim: Option<String>,
    #[serde(default)]
    pub observacao: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct PedidoColagem {
    pub linhas: Vec<LinhaColada>,
    /// Ano para datas `DD/MM`; padrão: o ano de hoje.
    #[serde(default)]
    pub ano: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct LinhaColadaPrevia {
    /// Número da linha (1, 2…).
    pub n: usize,
    /// Pessoa reconhecida (nome, apelido ou nome social idêntico, sem acento).
    pub pessoa: Option<PessoaSugerida>,
    /// Sugestões quando o nome não foi reconhecido (quem estava escalado primeiro).
    pub sugestoes: Vec<PessoaSugerida>,
    pub tipo_id: Option<String>,
    pub tipo_nome: Option<String>,
    pub inicio: Option<String>,
    pub fim: Option<String>,
    /// Afastamento sem "até": fica aberto (sem data de volta), não um dia só. A tela mostra
    /// "sem volta". Nos outros efeitos, "até" vazio continua sendo o dia do início.
    pub sem_volta: bool,
    pub impacto: Option<Impacto>,
    pub avisos: Vec<AvisoOcorrencia>,
    pub duplicatas: Vec<RefOcorrencia>,
    /// O que impede gravar a linha.
    pub erro: Option<String>,
    /// Pronto para `POST /ocorrencias/colar` (com a pessoa escolhida, se faltava).
    pub dados: Option<DadosOcorrencia>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PreviaColagem {
    pub linhas: Vec<LinhaColadaPrevia>,
    pub validas: usize,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct PedidoGravarColagem {
    /// As `dados` da prévia, na ordem.
    pub linhas: Vec<DadosOcorrencia>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ColagemGravada {
    /// Para desfazer: `POST /lotes/{lote_id}/desfazer`.
    pub lote_id: String,
    pub ids: Vec<String>,
}

fn data_colada(s: &str, ano: i32) -> Result<String, Erro> {
    let s = s.trim();
    if let Ok(d) = ler_data(s) {
        return Ok(formatar_data(d));
    }
    let partes: Vec<&str> = s.split('/').collect();
    let num = |x: &str| x.trim().parse::<i32>().ok();
    let (dia, mes, ano) = match partes.as_slice() {
        [d, m] => (num(d), num(m), Some(ano)),
        [d, m, a] => (num(d), num(m), num(a).map(|a| if a < 100 { 2000 + a } else { a })),
        _ => (None, None, None),
    };
    let (Some(dia), Some(mes), Some(ano)) = (dia, mes, ano) else {
        return Err(Erro::Invalido(format!("data \"{s}\" não reconhecida")));
    };
    let mes = time::Month::try_from(u8::try_from(mes).unwrap_or(0))
        .map_err(|_| Erro::Invalido(format!("data \"{s}\" não reconhecida")))?;
    Date::from_calendar_date(ano, mes, u8::try_from(dia).unwrap_or(0))
        .map(formatar_data)
        .map_err(|_| Erro::Invalido(format!("data \"{s}\" não existe")))
}

fn tipo_colado(
    tipos: &[ocorrencias::OcorrenciaTipoVista],
    s: &str,
) -> Option<ocorrencias::OcorrenciaTipoVista> {
    let n = normalizar_busca(s.trim());
    tipos
        .iter()
        .filter(|t| t.ativo)
        .find(|t| {
            t.id == s.trim()
                || normalizar_busca(&t.nome) == n
                || t.atalho.as_deref().is_some_and(|a| normalizar_busca(a) == n)
        })
        .cloned()
}

pub fn previa_colagem(
    conn: &Connection,
    vis: Visibilidade,
    p: &PedidoColagem,
) -> Result<PreviaColagem, Erro> {
    if p.linhas.is_empty() {
        return Err(Erro::Invalido("cole ao menos uma linha".into()));
    }
    if p.linhas.len() > MAX_LINHAS_COLADAS {
        return Err(Erro::Invalido(format!("no máximo {MAX_LINHAS_COLADAS} linhas de uma vez")));
    }
    let ano = p.ano.unwrap_or_else(|| relogio::hoje().year());
    let tipos = ocorrencias::listar_tipos(conn)?;
    let mut linhas = Vec::with_capacity(p.linhas.len());
    for (i, l) in p.linhas.iter().enumerate() {
        let mut saida = LinhaColadaPrevia {
            n: i + 1,
            pessoa: None,
            sugestoes: Vec::new(),
            tipo_id: None,
            tipo_nome: None,
            inicio: None,
            fim: None,
            sem_volta: false,
            impacto: None,
            avisos: Vec::new(),
            duplicatas: Vec::new(),
            erro: None,
            dados: None,
        };
        let mut erros: Vec<String> = Vec::new();
        let inicio = data_colada(&l.inicio, ano).map_err(|e| erros.push(e.to_string())).ok();
        let fim = match l.fim.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(f) => data_colada(f, ano).map_err(|e| erros.push(e.to_string())).ok(),
            None => None,
        };
        saida.inicio = inicio.clone();
        saida.fim = fim.clone();
        match tipo_colado(&tipos, &l.tipo) {
            Some(t) if vis.ve(t.classe_sensibilidade) => {
                saida.tipo_id = Some(t.id.clone());
                saida.tipo_nome = Some(t.nome.clone());
                if t.efeito.e_extra() {
                    erros.push("extra não entra pela colagem: lance na linha (pede a modalidade)".into());
                }
            }
            Some(_) => erros.push("tipo de classe que o seu papel não vê".into()),
            None => erros.push(format!("tipo \"{}\" não encontrado", l.tipo.trim())),
        }
        let dia = inicio.as_deref().and_then(|d| ler_data(d).ok()).unwrap_or_else(relogio::hoje);
        let cands = candidatas(conn, dia)?;
        let alvo = normalizar_busca(l.pessoa.trim());
        let exatas: Vec<&Candidata> = cands.iter().filter(|c| c.exatos.contains(&alvo)).collect();
        if let [c] = exatas.as_slice() {
            saida.pessoa = Some(c.s.clone());
        } else {
            let tokens: Vec<String> = alvo.split_whitespace().map(str::to_string).collect();
            let mut sug: Vec<PessoaSugerida> = cands
                .iter()
                .filter(|c| !tokens.is_empty() && casa_tokens(c, &tokens))
                .map(|c| c.s.clone())
                .collect();
            if sug.is_empty() {
                // Aproximação: qualquer parte do nome em comum.
                sug = cands
                    .iter()
                    .filter(|c| tokens.iter().any(|t| t.len() >= 3 && c.busca.contains(t.as_str())))
                    .map(|c| c.s.clone())
                    .collect();
            }
            saida.sugestoes = ordenar(sug);
            erros.push(if exatas.len() > 1 {
                format!("\"{}\" é ambíguo: escolha a pessoa", l.pessoa.trim())
            } else {
                format!("pessoa \"{}\" não encontrada", l.pessoa.trim())
            });
        }
        if let (Some(tipo_id), Some(inicio)) = (&saida.tipo_id, &inicio) {
            let aberto = l.fim.as_deref().is_none_or(|f| f.trim().is_empty())
                && tipos.iter().any(|t| &t.id == tipo_id && t.efeito.aceita_periodo_aberto());
            saida.sem_volta = aberto;
            let dados = DadosOcorrencia {
                pessoa_id: saida.pessoa.as_ref().map(|p| p.pessoa_id.clone()),
                tipo_id: tipo_id.clone(),
                inicio: inicio.clone(),
                fim: if aberto { None } else { fim.clone().or_else(|| Some(inicio.clone())) },
                observacao: l.observacao.clone(),
                ..Default::default()
            };
            if erros.is_empty() {
                match ocorrencias::previa(conn, vis, &dados, None) {
                    Ok((imp, av, dup)) => {
                        saida.impacto = Some(imp);
                        saida.avisos = av;
                        saida.duplicatas = dup;
                    }
                    Err(e) => erros.push(e.to_string()),
                }
            }
            saida.dados = Some(dados);
        }
        saida.erro = (!erros.is_empty()).then(|| erros.join("; "));
        linhas.push(saida);
    }
    let validas = linhas.iter().filter(|l| l.erro.is_none()).count();
    Ok(PreviaColagem { linhas, validas })
}

/// Grava as linhas coladas: tudo ou nada, com `lote_id` na auditoria.
pub fn gravar_colagem(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    p: &PedidoGravarColagem,
) -> Result<ColagemGravada, Erro> {
    if p.linhas.is_empty() {
        return Err(Erro::Invalido("nenhuma linha".into()));
    }
    if p.linhas.len() > MAX_LINHAS_COLADAS {
        return Err(Erro::Invalido(format!("no máximo {MAX_LINHAS_COLADAS} linhas de uma vez")));
    }
    let lote_id = relogio::novo_id();
    let _lote = EmLote::iniciar(&lote_id);
    let mut ids = Vec::with_capacity(p.linhas.len());
    let mut erros = Vec::new();
    for (i, d) in p.linhas.iter().enumerate() {
        if d.extra.is_some() {
            erros.push(format!("linha {}: extra não entra pela colagem", i + 1));
            continue;
        }
        tx.execute_batch("SAVEPOINT colar_linha")?;
        match ocorrencias::criar_ocorrencia(tx, usuario_id, vis, None, d) {
            Ok(g) => {
                tx.execute_batch("RELEASE colar_linha")?;
                ids.push(g.id);
            }
            Err(e) => {
                tx.execute_batch("ROLLBACK TO colar_linha; RELEASE colar_linha")?;
                erros.push(format!("linha {}: {e}", i + 1));
            }
        }
    }
    if !erros.is_empty() {
        return Err(Erro::InvalidoCodigo { codigo: "colagem_invalida", mensagem: erros.join("; ") });
    }
    Ok(ColagemGravada { lote_id, ids })
}

// =============================================================================================
// Anexo na linha
// =============================================================================================

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovoAnexo {
    /// Fotos ou PDF, já enviados por `POST /arquivos`, em ordem (várias fotos = um documento).
    pub arquivos: Vec<NovoArquivo>,
    /// Padrão pelo efeito: Atestado, Afastamento, Férias; senão Outros.
    #[serde(default)]
    pub categoria_id: Option<String>,
    #[serde(default)]
    pub observacao: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AnexoCriado {
    pub documento_id: String,
    /// Documentos que já têm algum destes arquivos.
    pub duplicata_de: Vec<RefDuplicata>,
}

/// O documento nasce classificado e ligado à ocorrência (o mesmo fluxo do atestado da fatia 3).
pub fn anexar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
    n: &NovoAnexo,
    derivado: Option<&BlobGravado>,
) -> Result<AnexoCriado, Erro> {
    let (_, o) = ocorrencias::atual(tx, id)?;
    let l = linha(tx, vis, id)?;
    if !l.completa || !vis.documentos {
        return Err(Erro::Proibido);
    }
    let Some(pessoa_id) = o.pessoa_id() else {
        return Err(Erro::Invalido("ocorrência sem pessoa não recebe documento".into()));
    };
    if n.arquivos.is_empty() {
        return Err(Erro::Invalido("envie a foto ou o PDF".into()));
    }
    let categoria_id = n.categoria_id.clone().unwrap_or_else(|| {
        match o.efeito() {
            EfeitoOcorrencia::Atestado => documentos::CATEGORIA_ATESTADO,
            EfeitoOcorrencia::Afastamento => CATEGORIA_AFASTAMENTO,
            EfeitoOcorrencia::Ferias => CATEGORIA_FERIAS,
            _ => CATEGORIA_OUTROS,
        }
        .to_string()
    });
    let cat = documentos::categoria(tx, &categoria_id).map_err(|e| match e {
        Erro::NaoEncontrado => Erro::Invalido("categoria inexistente".into()),
        e => e,
    })?;
    if !cat.ativa {
        return Err(Erro::Invalido(format!("a categoria {} está inativa: reative-a em Ajustes", cat.nome)));
    }
    if !vis.ve(cat.classe_sensibilidade) {
        return Err(Erro::Proibido);
    }
    let observacao = opcional(n.observacao.as_deref(), 500, "observação")?;
    let br = |s: &str| ler_data(s).map(zeris_dominio::vigencia::br).unwrap_or_else(|_| s.to_string());
    let titulo = match l.fim.as_deref() {
        Some(f) if f != l.inicio => format!("{} de {} a {}", l.tipo_nome, br(&l.inicio), br(f)),
        _ => format!("{} de {}", l.tipo_nome, br(&l.inicio)),
    };
    let g = Gravacao {
        pessoa_id: Some(pessoa_id),
        categoria_id: &cat.id,
        classe: cat.classe_sensibilidade,
        titulo: &titulo,
        data_referencia: Some(&l.inicio),
        valido_ate: None,
        observacao: observacao.as_deref(),
        a_classificar: false,
        origem: OrigemDocumento::Upload,
        caminho_origem: None,
        data_sugerida: None,
    };
    let documento = documentos::gravar(tx, usuario_id, &g, &n.arquivos, derivado)?;
    let ligacao = NovaLigacao { alvo_tipo: AlvoLigacao::Ocorrencia, alvo_id: id.to_string() };
    documentos::inserir_ligacao(tx, &documento, &ligacao)?;
    let d = documentos::carregar(tx, &documento)?;
    let extra = json!({ "acao": "anexo_da_ocorrencia", "paginas": n.arquivos.len(), "ligacoes": [ligacao] });
    auditar(
        tx,
        "criacao",
        "documento",
        &documento,
        usuario_id,
        None,
        Some(documentos::resumo(&d, &cat.nome, extra)),
    )?;
    let shas: Vec<String> = n.arquivos.iter().map(|a| a.sha256.clone()).collect();
    Ok(AnexoCriado {
        duplicata_de: documentos::duplicatas(tx, Some(&documento), &shas)?,
        documento_id: documento,
    })
}

// =============================================================================================
// Atestados do mês: anexos em ZIP
// =============================================================================================

/// Um arquivo do ZIP.
#[derive(Debug, Clone)]
pub struct ItemZip {
    pub sha256: String,
    pub nome: String,
}

fn nome_seguro(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_alphanumeric() || " -_.,()".contains(c) { c } else { '_' })
        .collect::<String>()
        .trim()
        .to_string()
}

fn extensao(mime: &str) -> &'static str {
    match mime {
        "application/pdf" => "pdf",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/heic" => "heic",
        _ => "bin",
    }
}

/// Seleciona os anexos dos atestados que se sobrepõem à competência e registra o acesso em
/// `acesso_sensivel` (tipo `zip`, com os ids). Chamado dentro da transação de escrita.
pub fn preparar_zip(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    comp: &str,
) -> Result<Vec<ItemZip>, Erro> {
    if !vis.documentos || !vis.saude {
        return Err(Erro::Proibido);
    }
    let c = competencia(comp)?;
    let ini = formatar_data(c.primeiro_dia());
    let fim = formatar_data(c.fim_exclusivo().previous_day().unwrap_or(c.primeiro_dia()));
    let mut stmt = tx.prepare(&format!(
        "SELECT DISTINCT d.id, d.titulo, d.classe_sensibilidade, p.nome, o.inicio,
                (SELECT x.blob_sha256 FROM documento_versao x WHERE x.documento_id = d.id ORDER BY x.n DESC LIMIT 1)
         FROM ocorrencia o JOIN ocorrencia_tipo t ON t.id = o.tipo_id
         JOIN documento_ligacao l ON l.alvo_tipo = 'ocorrencia' AND l.alvo_id = o.id
         JOIN documento d ON d.id = l.documento_id
         LEFT JOIN pessoa p ON p.id = d.pessoa_id
         WHERE o.excluida_em IS NULL AND t.efeito = 'atestado' AND d.estado = 'ativo'
           AND o.inicio <= ?2 AND {fim} >= ?1
         ORDER BY p.nome COLLATE NOCASE, o.inicio",
        fim = ocorrencias::FIM_EFETIVO_SQL
    ))?;
    type Bruto = (String, String, String, Option<String>, String, Option<String>);
    let brutos: Vec<Bruto> = stmt
        .query_map(params![ini, fim], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        })?
        .collect::<Result<_, _>>()?;
    drop(stmt);
    let mut itens = Vec::new();
    let mut ids = Vec::new();
    let mut nomes = HashSet::new();
    for (id, titulo, classe, pessoa, inicio, sha) in brutos {
        if !vis.ve(classe_bd(&classe)?) {
            continue;
        }
        let Some(sha) = sha else { continue };
        let mime: String = tx.query_row("SELECT mime FROM blob WHERE sha256 = ?1", [&sha], |r| r.get(0))?;
        let base =
            nome_seguro(&format!("{} - {} - {}", pessoa.as_deref().unwrap_or("sem pessoa"), inicio, titulo));
        let mut nome = format!("{base}.{}", extensao(&mime));
        let mut k = 2;
        while !nomes.insert(nome.clone()) {
            nome = format!("{base} ({k}).{}", extensao(&mime));
            k += 1;
        }
        ids.push(id);
        itens.push(ItemZip { sha256: sha, nome });
    }
    if itens.is_empty() {
        return Err(Erro::InvalidoCodigo {
            codigo: "sem_anexos",
            mensagem: format!("nenhum atestado com anexo em {c}"),
        });
    }
    tx.execute(
        "INSERT INTO acesso_sensivel (ocorrido_em, usuario_id, classe, tipo, alvo) VALUES (?1, ?2, ?3, 'zip', ?4)",
        params![
            relogio::agora(),
            usuario_id,
            ClasseSensibilidade::Saude.como_str(),
            json!({ "visao": "atestados_do_mes", "competencia": c.to_string(), "n": ids.len(), "documentos": ids })
                .to_string()
        ],
    )?;
    Ok(itens)
}

/// Monta o ZIP (sem compressão: PDF e fotos já vêm comprimidos).
pub fn montar_zip(armazem: &ArmazemBlobs, itens: &[ItemZip]) -> Result<Vec<u8>, Erro> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opcoes = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for i in itens {
        let mut f = armazem.abrir_leitura(&i.sha256).map_err(|e| Erro::interno(e.to_string()))?;
        let mut bytes = Vec::new();
        f.read_to_end(&mut bytes).map_err(|e| Erro::interno(e.to_string()))?;
        zip.start_file(i.nome.as_str(), opcoes).map_err(|e| Erro::interno(e.to_string()))?;
        zip.write_all(&bytes).map_err(|e| Erro::interno(e.to_string()))?;
    }
    Ok(zip.finish().map_err(|e| Erro::interno(e.to_string()))?.into_inner())
}
