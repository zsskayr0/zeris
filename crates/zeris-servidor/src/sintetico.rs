//! Gerador de dados sintéticos para desenvolvimento, previews e e2e (ADR 0016).
//!
//! Tudo é **claramente fictício**: os sobrenomes são "Exemplo", "de Teste", "Protótipo"…, a
//! instituição se chama "Instituição Fictícia de Exemplo", os telefones usam o DDD inexistente
//! `00`, os e-mails o domínio reservado `.invalid` e os valores de salário são redondos.
//! Os CPFs têm dígito verificador válido (o servidor exige), mas são **sorteados na hora da
//! execução**: nenhum CPF fica escrito no código. O mesmo vale para PIS e CNH.
//! Documentos anexos são PDFs e PNGs gerados na hora, marcados como fictícios.
//! Só roda num banco **sem usuários**: um banco de produção nunca é tocado.

use std::collections::HashSet;
use std::time::Duration;

use rusqlite::Transaction;
use serde_json::json;
use time::{Date, Month};
use zeris_dominio::ficha::{CategoriaCnh, CorRaca, Escolaridade, EstadoCivil, ItemLista, Uf};
use zeris_dominio::{Competencia, Cpf, Papel, Pis, TipoVinculo, formatar_data};

use crate::auth::{self, Autor, NovoUsuario};
use crate::blobs::{ArmazemBlobs, BlobGravado};
use crate::contas::{self, LinkGerado};
use crate::erro::Erro;
use crate::pessoas::{
    self, AlteracaoCampo, CampoPessoa, ComoAlterar, Desligamento, NovaPessoa, NovoVinculo, Readmissao,
    TipoAlteracao, TipoEscala, ValorCampo, ValorVinculo,
};
use crate::{cadastros, documentos, escala, ficha, ocorrencias, paginas, triagem};
use crate::{preferencias, relogio};

pub const NOME_INSTITUICAO: &str = "Instituição Fictícia de Exemplo";
/// Senha padrão das contas sintéticas (só para desenvolvimento; nunca use em produção).
pub const SENHA_PADRAO: &str = "senha-sintetica-123";

const PRENOMES: &[&str] = &[
    "Ana", "Bruno", "Carla", "Davi", "Elisa", "Felipe", "Gabriela", "Heitor", "Iara", "João", "Lívia",
    "Marcos", "Nina", "Otávio", "Paula", "Rafael", "Sofia", "Tiago", "Valéria", "Yuri",
];
/// Substantivos neutros (concordam com qualquer prenome) que denunciam a ficção.
const SOBRENOMES: &[&str] = &["Exemplo", "de Teste", "Demonstração", "Protótipo", "Amostra", "Ensaio"];
const APARELHOS: &[&str] = &["Celular fictício", "Notebook de teste", "Tablet de exemplo"];

/// Sequência pseudoaleatória reprodutível (mesma semente → mesmos dados).
struct Sorteio(u64);

impl Sorteio {
    fn proximo(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn ate(&mut self, n: usize) -> usize {
        usize::try_from(self.proximo() % n as u64).unwrap_or(0)
    }
}

#[derive(Debug, Clone)]
pub struct Opcoes {
    pub semente: u64,
    /// Usuários além dos três fixos (`direcao`, `administrativo`, `consulta`).
    pub usuarios_extras: usize,
    pub senha: String,
    pub duracao_sessao: Duration,
    /// Pessoas fictícias (ficha do funcionário), com histórico de vigências variado.
    pub pessoas: usize,
    /// Armazém para os anexos fictícios; sem ele, as pessoas ficam sem documentos.
    pub blobs: Option<ArmazemBlobs>,
}

impl Default for Opcoes {
    fn default() -> Self {
        Self {
            semente: 2026,
            usuarios_extras: 6,
            senha: SENHA_PADRAO.into(),
            duracao_sessao: Duration::from_secs(90 * 24 * 3600),
            pessoas: 30,
            blobs: None,
        }
    }
}

#[derive(Debug)]
pub struct UsuarioCriado {
    pub login: String,
    pub nome: String,
    pub papel: Papel,
    pub ativo: bool,
}

#[derive(Debug)]
pub struct Resumo {
    pub usuarios: Vec<UsuarioCriado>,
    /// Convites de cadastro pendentes, com o token (o link só pode ser mostrado agora).
    pub convites_pendentes: Vec<(String, LinkGerado)>,
    /// Link de redefinição pendente: `(login, link)`.
    pub redefinicao: (String, LinkGerado),
    pub convites_expirados: usize,
    pub convites_revogados: usize,
    pub pessoas: usize,
    pub cargos: usize,
    pub equipes: usize,
    pub documentos: usize,
    /// Documentos fictícios na fila "a classificar".
    pub a_classificar: usize,
}

fn sem_acento(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'á' | 'â' | 'ã' | 'à' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'ó' | 'ô' | 'õ' => 'o',
            'ú' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

/// Popula um banco vazio. Recusa se já houver qualquer usuário.
pub fn popular(tx: &Transaction<'_>, o: &Opcoes) -> Result<Resumo, Erro> {
    let usuarios: i64 = tx.query_row("SELECT count(*) FROM usuario", [], |r| r.get(0))?;
    if usuarios > 0 {
        return Err(Erro::ConflitoCodigo {
            codigo: "banco_com_usuarios",
            mensagem: "o gerador sintético só roda num banco sem usuários".into(),
        });
    }
    let mut sorteio = Sorteio(o.semente.max(1));
    let mut criados = Vec::new();
    let mut ids = Vec::new();

    tx.execute(
        "INSERT INTO configuracao (chave, valor, atualizado_em) VALUES (?1, ?2, ?3)",
        rusqlite::params![contas::CHAVE_NOME_INSTITUICAO, NOME_INSTITUICAO, crate::relogio::agora()],
    )?;

    let mut criar = |login: String, nome: String, papel: Papel| -> Result<String, Erro> {
        let id = auth::criar_usuario(
            tx,
            NovoUsuario { login: &login, nome: &nome, papel, senha: &o.senha, trocar_senha: false },
            Autor::Nenhum,
            "sintetico",
            None,
        )?;
        criados.push(UsuarioCriado { login, nome, papel, ativo: true });
        Ok(id)
    };

    // Os três fixos, um por papel, para e2e e previews.
    let direcao = criar("direcao".into(), "Diretora Exemplo".into(), Papel::Direcao)?;
    ids.push(direcao.clone());
    ids.push(criar("administrativo".into(), "Assistente Fictícia".into(), Papel::Administrativo)?);
    ids.push(criar("consulta".into(), "Consulta de Teste".into(), Papel::Consulta)?);

    for i in 0..o.usuarios_extras {
        let prenome = PRENOMES[sorteio.ate(PRENOMES.len())];
        let sobrenome = SOBRENOMES[sorteio.ate(SOBRENOMES.len())];
        let papel = [Papel::Administrativo, Papel::Consulta, Papel::Consulta][sorteio.ate(3)];
        let login = format!("{}.{}", sem_acento(&prenome.to_lowercase()), i + 1);
        ids.push(criar(login, format!("{prenome} {sobrenome}"), papel)?);
    }

    // Aparelhos e preferências variadas, para as telas não nascerem vazias.
    for (i, id) in ids.iter().enumerate() {
        if i % 2 == 0 {
            let aparelho = APARELHOS[sorteio.ate(APARELHOS.len())];
            auth::abrir_sessao(tx, id, aparelho, o.duracao_sessao)?;
        }
        if i % 3 == 1 {
            let matiz = sorteio.ate(360);
            preferencias::atualizar(
                tx,
                id,
                &serde_json::json!({ "tema": "claro", "avatar_matiz": matiz, "menu_recolhido": true }),
            )?;
        }
    }

    // Um usuário desativado (o último extra, se houver).
    if o.usuarios_extras > 0 {
        let id = ids.last().expect("há extras").clone();
        contas::alterar_usuario(
            tx,
            &direcao,
            &id,
            contas::AlteracaoUsuario { ativo: Some(false), ..Default::default() },
        )?;
        if let Some(u) = criados.last_mut() {
            u.ativo = false;
        }
    }

    // Convites: dois pendentes, um expirado e um revogado.
    let mut convites_pendentes = Vec::new();
    for (nome, papel) in
        [("Pessoa Convidada Exemplo", Papel::Consulta), ("Nova Assistente Fictícia", Papel::Administrativo)]
    {
        convites_pendentes.push((nome.to_string(), contas::criar_convite(tx, &direcao, nome, papel)?));
    }
    let expirado = contas::criar_convite(tx, &direcao, "Convite Vencido de Teste", Papel::Consulta)?;
    tx.execute("UPDATE convite SET expira_em = '2026-01-01T00:00:00.000Z' WHERE id = ?1", [&expirado.id])?;
    let revogado = contas::criar_convite(tx, &direcao, "Convite Cancelado de Teste", Papel::Consulta)?;
    contas::revogar_convite(tx, &direcao, &revogado.id)?;

    // Uma redefinição pendente para a conta de consulta.
    let redefinicao = contas::gerar_redefinicao(tx, Some(&direcao), &ids[2], "sintetico")?;

    let (cargos, equipes) = popular_cadastros(tx, &direcao)?;
    let extras = popular_cadastros_ficha(tx, &direcao)?;
    let mut anexos = Anexos { blobs: o.blobs.as_ref(), criados: 0 };
    let pessoas =
        popular_pessoas(tx, &direcao, &mut sorteio, o.pessoas, &cargos, &equipes, &extras, &mut anexos)?
            + popular_duplicada(tx, &direcao, &cargos)?;
    popular_escala(tx, &direcao, &equipes)?;
    popular_ocorrencias(tx, &direcao)?;
    let a_classificar = match o.blobs.as_ref() {
        Some(b) => popular_a_classificar(tx, &ids[2], b)?,
        None => 0,
    };

    Ok(Resumo {
        usuarios: criados,
        convites_pendentes,
        redefinicao: ("consulta".into(), redefinicao),
        convites_expirados: 1,
        convites_revogados: 1,
        pessoas,
        cargos: cargos.len(),
        equipes: equipes.len(),
        documentos: anexos.criados,
        a_classificar,
    })
}

/// Nome do fornecedor fictício do extra terceirizado (D31: o nome fica nos dados).
pub const FORNECEDOR_FICTICIO: &str = "Cuidados Exemplo Terceirizados";

/// Um mês fictício de ocorrências (F2, fatia 1), na competência anterior à de hoje: falta,
/// falta parcial, atestado cruzando a virada do mês, feriado trabalhado, advertência, anotação
/// e os 5 tipos de extra (D31), o terceirizado com um fornecedor fictício. Valores informados (iguais aos de D31): antes de 07/12/2026 não há
/// padrão vigente.
fn popular_ocorrencias(tx: &Transaction<'_>, autor: &str) -> Result<(), Erro> {
    use crate::grade;
    let vis = pessoas::Visibilidade::de(Papel::Direcao);
    let mes = Competencia::da_data(relogio::hoje()).anterior();
    let d = |n: u8| -> String {
        formatar_data(
            Date::from_calendar_date(mes.ano(), Month::try_from(mes.mes()).expect("mês"), n).expect("dia"),
        )
    };
    let ultimo = mes.quantidade_dias();
    let seguinte = mes.proxima();
    let d_seguinte = |n: u8| -> String {
        formatar_data(
            Date::from_calendar_date(seguinte.ano(), Month::try_from(seguinte.mes()).expect("mês"), n)
                .expect("dia"),
        )
    };
    let tipo = |efeito: &str| -> Result<String, Erro> {
        Ok(tx.query_row(
            "SELECT id FROM ocorrencia_tipo WHERE efeito = ?1 AND ativo = 1 ORDER BY criado_em LIMIT 1",
            [efeito],
            |r| r.get(0),
        )?)
    };
    // Plantonistas CLT abertos desde antes do mês.
    let mut stmt = tx.prepare(
        "SELECT DISTINCT v.pessoa_id FROM vinculo v JOIN vinculo_escala e ON e.vinculo_id = v.id
         WHERE v.tipo = 'clt' AND v.encerramento IS NULL AND v.encerramento_desconhecido = 0 AND v.inicio <= ?1
           AND e.tipo_escala = 'plantao_12x36' AND e.inicio <= ?1 AND e.fim IS NULL
         ORDER BY v.matricula LIMIT 8",
    )?;
    let plantonistas: Vec<String> = stmt.query_map([d(1)], |r| r.get(0))?.collect::<Result<_, _>>()?;
    drop(stmt);
    let mut stmt = tx.prepare(
        "SELECT v.pessoa_id FROM vinculo v WHERE v.tipo = 'externo_extra' AND v.encerramento IS NULL
         ORDER BY v.criado_em LIMIT 2",
    )?;
    let externos: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    drop(stmt);
    if plantonistas.len() < 8 {
        return Ok(());
    }
    let p = |i: usize| plantonistas[i].clone();
    let lancar = |dados: serde_json::Value| -> Result<String, Erro> {
        Ok(ocorrencias::criar_ocorrencia(tx, autor, vis, None, &de_json(dados)?)?.id)
    };
    let falta = lancar(json!({ "pessoa_id": p(0), "tipo_id": tipo("falta")?, "inicio": d(3), "fim": d(3),
                               "observacao": "Falta fictícia" }))?;
    lancar(json!({ "pessoa_id": p(1), "tipo_id": tipo("falta_parcial")?, "inicio": d(5), "minutos": 120,
                   "observacao": "Saída antecipada fictícia" }))?;
    // Atestado que cruza a virada do mês.
    let atestado = lancar(json!({ "pessoa_id": p(2), "tipo_id": tipo("atestado")?, "inicio": d(ultimo - 2),
                                  "fim": d_seguinte(2) }))?;
    lancar(json!({ "pessoa_id": p(3), "tipo_id": tipo("feriado_trabalhado")?, "inicio": d(15) }))?;
    lancar(json!({ "pessoa_id": p(4), "tipo_id": tipo("advertencia")?, "inicio": d(8),
                   "observacao": "Advertência fictícia" }))?;
    lancar(json!({ "pessoa_id": p(5), "tipo_id": tipo("anotacao")?, "inicio": d(9),
                   "observacao": "Anotação fictícia" }))?;
    let extra = tipo("extra")?;
    lancar(json!({ "pessoa_id": p(6), "tipo_id": extra, "inicio": d(3), "cobre_ocorrencia_id": falta,
                   "extra": { "modalidade": "interno_holerite", "percentual": 6067 } }))?;
    lancar(json!({ "pessoa_id": p(7), "tipo_id": extra, "inicio": d(12),
                   "extra": { "modalidade": "interno_por_fora", "valor_centavos": 15000,
                              "pagamento": "pago", "pago_em": d(20) } }))?;
    // Externos já cadastrados (a pessoa criada na hora, `externo_novo`, fica para os testes:
    // aqui ela mudaria a contagem de pessoas do gerador).
    if let (Some(conhecido), Some(emergencia)) = (externos.first(), externos.last()) {
        lancar(json!({ "pessoa_id": conhecido, "tipo_id": extra, "inicio": d(14),
                       "extra": { "modalidade": "externo_conhecido", "valor_centavos": 15000 } }))?;
        let linha: grade::NovaLinha = de_json(json!({
            "pessoa_id": emergencia, "tipo_id": extra, "inicio": d(16),
            "extra": { "modalidade": "externo_emergencia", "valor_centavos": 15000 },
        }))?;
        grade::criar_linha(tx, autor, vis, &linha)?;
    }
    let fornecedor = crate::fornecedores::criar(
        tx,
        autor,
        &de_json(json!({ "nome": FORNECEDOR_FICTICIO, "contato": "contato@exemplo.invalid" }))?,
    )?;
    lancar(json!({ "tipo_id": extra, "inicio": d(ultimo - 1), "cobre_ocorrencia_id": atestado,
                   "extra": { "modalidade": "terceirizado", "valor_centavos": 23000, "fornecedor_id": fornecedor } }))?;
    // Trocas de plantão fictícias (F2, fatia 2): uma de mão dupla e uma só de ida, nos primeiros
    // dias que cada par tem plantão a partir do dia 18.
    for (a, b, mao_dupla) in [(p(1), p(5), true), (p(3), p(7), false)] {
        'busca: for x in 18..=ultimo.min(26) {
            for y in (x + 1)..=(x + 4).min(ultimo) {
                let pedido: crate::trocas::PedidoTroca = de_json(json!({
                    "pessoa_a": a, "dia_x": d(x), "pessoa_b": b,
                    "dia_y": if mao_dupla { Some(d(y)) } else { None },
                    "observacao": "Troca fictícia",
                }))?;
                if crate::trocas::gravar(tx, autor, vis, &pedido).is_ok() {
                    break 'busca;
                }
                if !mao_dupla {
                    break;
                }
            }
        }
    }
    Ok(())
}

/// Fila "a classificar" (fatia 3), enviada pela conta de consulta: nomes de arquivo que
/// exercitam as sugestões (pessoa no nome ou na pasta, palavra-chave, data do EXIF), uma foto
/// em duas páginas, uma duplicata e um arquivo fora de escopo. Só imagens e PDFs gerados agora.
fn popular_a_classificar(tx: &Transaction<'_>, autor: &str, blobs: &ArmazemBlobs) -> Result<usize, Erro> {
    let vis = pessoas::Visibilidade::de(Papel::Consulta);
    let mut stmt = tx.prepare("SELECT nome FROM pessoa WHERE mesclada_em IS NULL ORDER BY nome LIMIT 3")?;
    let nomes: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    drop(stmt);
    let arquivo = |nome: &str| -> String {
        let p: Vec<String> = sem_acento(nome).to_lowercase().split_whitespace().map(str::to_string).collect();
        p.join("_")
    };
    let gravar = |bytes: Vec<u8>| -> Result<String, Erro> {
        let blob =
            blobs.gravar(bytes.as_slice()).map_err(|e| Erro::interno(format!("blob sintético: {e}")))?;
        documentos::registrar_envio(tx, autor, vis, &blob)?;
        Ok(blob.sha256)
    };
    let mut criados = 0;
    let mut enviar = |corpo: serde_json::Value, derivado: Option<&BlobGravado>| -> Result<(), Erro> {
        triagem::criar(tx, autor, vis, &de_json(corpo)?, derivado)?;
        criados += 1;
        Ok(())
    };
    let primeiro = nomes.first().cloned().unwrap_or_else(|| "Pessoa Exemplo".into());
    let segundo = nomes.get(1).cloned().unwrap_or_else(|| primeiro.clone());
    let atestado = gravar(png_sintetico(901))?;
    enviar(
        json!({ "arquivo_sha256": atestado, "nome_original": format!("atestado_{}.png", arquivo(&primeiro)),
                "origem": "compartilhamento", "data_sugerida": formatar_data(relogio::hoje()), "data_sugerida_origem": "exif" }),
        None,
    )?;
    enviar(
        json!({ "arquivo_sha256": gravar(pdf_sintetico("Carteira de trabalho", &segundo))?, "nome_original": "ctps.pdf",
                "caminho_origem": format!("RH/{segundo}") }),
        None,
    )?;
    // Duas fotos do mesmo papel: um documento com PDF derivado.
    let (f1, f2) = (png_sintetico(902), png_sintetico(903));
    let pdf = match paginas::gerar_pdf(&[f1.clone(), f2.clone()])? {
        paginas::Derivacao::Gerado(b) => {
            Some(blobs.gravar(b.as_slice()).map_err(|e| Erro::interno(format!("PDF sintético: {e}")))?)
        }
        paginas::Derivacao::SemDecodificador => None,
    };
    enviar(
        json!({ "arquivo_sha256": gravar(f1)?, "nome_original": "IMG_0001.png", "origem": "celular",
                "mais_paginas": [{ "sha256": gravar(f2)?, "nome_original": "IMG_0002.png" }],
                "data_sugerida": formatar_data(relogio::hoje()), "data_sugerida_origem": "arquivo" }),
        pdf.as_ref(),
    )?;
    // O mesmo atestado reenviado: aparece como duplicata.
    gravar(png_sintetico(901))?;
    enviar(
        json!({ "arquivo_sha256": atestado, "nome_original": "atestado (1).png", "origem": "compartilhamento" }),
        None,
    )?;
    enviar(
        json!({ "arquivo_sha256": gravar(pdf_sintetico("Cardápio da semana", "Cozinha"))?,
                "nome_original": "cardapio_semana.pdf", "caminho_origem": "Administrativo" }),
        None,
    )?;
    Ok(criados)
}

/// Cargos com salário fictício (valores redondos, só para as telas) e um reajuste.
const CARGOS: &[(&str, i64)] = &[
    ("Cuidador de Idosos", 200_000),
    ("Técnico de Enfermagem", 260_000),
    ("Auxiliar de Serviços Gerais", 180_000),
    ("Cozinheiro", 210_000),
    ("Enfermeiro", 380_000),
];

/// Equipes de plantão 12x36: `(código, turno, início, fim, âncora)`.
const EQUIPES: &[(&str, &str, &str, &str, &str)] = &[
    ("PL1D", "D", "07:00", "19:00", "2019-01-01"),
    ("PL2D", "D", "07:00", "19:00", "2019-01-02"),
    ("PL1N", "N", "19:00", "07:00", "2019-01-01"),
    ("PL2N", "N", "19:00", "07:00", "2019-01-02"),
];

const MOTIVOS_DESLIGAMENTO: &[&str] =
    &["Pedido de demissão (fictício)", "Término de contrato (fictício)", "Dispensa (fictícia)"];

fn de_json<T: serde::de::DeserializeOwned>(v: serde_json::Value) -> Result<T, Erro> {
    serde_json::from_value(v).map_err(|e| Erro::interno(format!("gerador sintético: {e}")))
}

fn popular_cadastros(tx: &Transaction<'_>, autor: &str) -> Result<(Vec<String>, Vec<String>), Erro> {
    let mut cargos = Vec::new();
    for (nome, salario) in CARGOS {
        let novo =
            de_json(json!({ "nome": nome, "salario_centavos": salario, "a_partir_de": "2019-01-01" }))?;
        cargos.push(cadastros::criar_cargo(tx, autor, &novo)?);
    }
    // Reajuste fictício do primeiro cargo em 2025.
    let como = ComoAlterar {
        a_partir_de: "2025-01-01",
        tipo: TipoAlteracao::Mudanca,
        motivo: Some("Reajuste anual (fictício)"),
        versao_vista: None,
    };
    cadastros::alterar_salario_cargo(tx, autor, &cargos[0], Some(CARGOS[0].1 + 12_000), como)?;
    let mut equipes = Vec::new();
    for (codigo, turno, inicio, fim, ancora) in EQUIPES {
        let nova = de_json(json!({
            "codigo": codigo, "turno": turno, "hora_inicio": inicio, "hora_fim": fim, "ancora": ancora,
            "nome": format!("Equipe {codigo} (exemplo)"),
        }))?;
        equipes.push(cadastros::criar_equipe(tx, autor, &nova)?);
    }
    Ok((cargos, equipes))
}

impl Sorteio {
    fn data(&mut self, ano_min: i32, anos: usize) -> Date {
        let ano = ano_min + self.ate(anos) as i32;
        let mes = Month::try_from(1 + self.ate(12) as u8).unwrap_or(Month::January);
        Date::from_calendar_date(ano, mes, 1 + self.ate(28) as u8).expect("dia até 28 sempre existe")
    }

    /// CPF com dígito verificador válido, sorteado agora (nunca escrito no código).
    fn cpf(&mut self, usados: &mut HashSet<String>) -> Cpf {
        loop {
            let mut base = [0u8; 9];
            for d in &mut base {
                *d = self.ate(10) as u8;
            }
            if let Some(c) = Cpf::de_base(base)
                && usados.insert(c.digitos().to_string())
            {
                return c;
            }
        }
    }

    /// Telefone com o DDD inexistente 00.
    fn telefone(&mut self) -> String {
        format!("(00) 0{:04}-{:04}", self.ate(10_000), self.ate(10_000))
    }
}

/// O que acontece com cada pessoa gerada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Roteiro {
    /// CLT desligada e readmitida (dois vínculos).
    Readmitida,
    /// Vínculo legado encerrado em data desconhecida.
    Legado,
    Desligada,
    Externo,
    Contrato,
    Informal,
    /// CLT ativa no plantão 12x36.
    Plantao,
    /// CLT ativa no expediente 5x2.
    Expediente,
}

fn roteiro(i: usize) -> Roteiro {
    match i {
        0 => Roteiro::Readmitida,
        1 => Roteiro::Legado,
        2..=4 => Roteiro::Desligada,
        5..=7 => Roteiro::Externo,
        8 | 9 => Roteiro::Contrato,
        10..=12 => Roteiro::Informal,
        i if i % 6 == 0 => Roteiro::Expediente,
        _ => Roteiro::Plantao,
    }
}

/// Um cadastro duplicado de propósito (F1, fatia 4b): a mesma pessoa fictícia cadastrada duas
/// vezes, com grafias diferentes e vínculos em períodos que não se sobrepõem, para treinar a
/// mescla. Devolve quantas pessoas criou.
fn popular_duplicada(tx: &Transaction<'_>, autor: &str, cargos: &[String]) -> Result<usize, Erro> {
    let data = |a, m, d| Date::from_calendar_date(a, m, d).expect("data fixa");
    let mut antigo = vinculo(TipoVinculo::Informal, Some(data(2020, Month::March, 2)));
    antigo.cargo_id = Some(cargos[2].clone());
    antigo.tipo_escala = Some(TipoEscala::Expediente5x2);
    let primeira = pessoas::criar(
        tx,
        autor,
        &NovaPessoa {
            nome: "Duplicada Exemplo da Silva".into(),
            nome_social: None,
            apelido: Some("Dupla".into()),
            cpf: None,
            telefone: Some("(00) 0000-0098".into()),
            email: None,
            nascimento: Some("1990-05-17".into()),
            pix_chave: None,
            vinculo: antigo,
        },
        "sintetico",
    )?;
    pessoas::desligar(
        tx,
        autor,
        &primeira.vinculo_id,
        &pessoas::Desligamento {
            data: Some("2021-08-31".into()),
            desconhecida: false,
            motivo: Some("fim do contrato (fictício)".into()),
            ultima_informacao: None,
        },
        "sintetico",
    )?;
    let mut atual = vinculo(TipoVinculo::Clt, Some(data(2023, Month::February, 1)));
    atual.cargo_id = Some(cargos[2].clone());
    atual.tipo_escala = Some(TipoEscala::Expediente5x2);
    pessoas::criar(
        tx,
        autor,
        &NovaPessoa {
            nome: "Duplicada Exemplo Silva".into(),
            nome_social: None,
            apelido: None,
            cpf: None,
            telefone: None,
            email: Some("duplicada@exemplo.invalid".into()),
            nascimento: Some("1990-05-17".into()),
            pix_chave: None,
            vinculo: atual,
        },
        "sintetico",
    )?;
    Ok(2)
}

fn vinculo(tipo: TipoVinculo, inicio: Option<Date>) -> NovoVinculo {
    NovoVinculo {
        tipo,
        inicio: inicio.map(formatar_data),
        cargo_id: None,
        cargo_confianca: false,
        departamento_id: None,
        inicio_atividades: None,
        primeiro_emprego: None,
        aso_data: None,
        sindicato_id: None,
        tipo_escala: None,
        equipe_id: None,
        turno: None,
        codigo_contabilidade: None,
        // Sem número: vale o sugerido (o externo fica sem matrícula).
        matricula: None,
        especialidade: None,
        salario_individual_centavos: None,
        historico: false,
        plantao_a_definir: false,
    }
}

fn mudar(
    tx: &Transaction<'_>,
    autor: &str,
    vinculo_id: &str,
    valor: ValorVinculo,
    data: Date,
    tipo: TipoAlteracao,
    motivo: Option<&str>,
) -> Result<(), Erro> {
    let a_partir_de = formatar_data(data);
    let como = ComoAlterar { a_partir_de: &a_partir_de, tipo, motivo, versao_vista: None };
    pessoas::alterar_serie_vinculo(tx, autor, vinculo_id, valor, como)?;
    Ok(())
}

/// Pessoas com histórico variado: mudanças, correções, mudança agendada, salário individual,
/// desligadas, legado sem data, readmitida, externos e contratos.
/// Feriados fictícios, marcados como exemplo: `(dias a partir de hoje, nome, abrangência)`.
/// Os nacionais reais não são pré-carregados: a Direção os confirma pelas sugestões, que citam a lei.
const FERIADOS_EXEMPLO: &[(i64, &str, &str)] = &[
    (-30, "Padroeira local (exemplo)", "municipal"),
    (10, "Aniversário da cidade (exemplo)", "municipal"),
    (45, "Data estadual (exemplo)", "estadual"),
];

/// Líderes com vigência e feriados de exemplo. As três primeiras equipes têm líder (na primeira,
/// a liderança mudou há pouco); a última fica sem líder, um estado válido que a tela mostra.
fn popular_escala(tx: &Transaction<'_>, autor: &str, equipes: &[String]) -> Result<(), Erro> {
    let hoje = relogio::hoje();
    let hoje_txt = formatar_data(hoje);
    let recente = dia(hoje, -20);
    let mut stmt = tx.prepare(
        "SELECT v.pessoa_id FROM vinculo_escala e JOIN vinculo v ON v.id = e.vinculo_id
         WHERE e.equipe_id = ?1 AND e.inicio <= ?2 AND (e.fim IS NULL OR e.fim > ?2)
           AND v.encerramento IS NULL AND v.encerramento_desconhecido = 0
         ORDER BY v.matricula LIMIT 2",
    )?;
    for (n, equipe) in equipes.iter().take(equipes.len().saturating_sub(1)).enumerate() {
        let membros: Vec<String> =
            stmt.query_map([equipe, &hoje_txt], |r| r.get(0))?.collect::<Result<_, _>>()?;
        let mut lideres = vec![("2025-01-01", membros.first())];
        if n == 0 {
            lideres.push((recente.as_str(), membros.get(1)));
        }
        for (a_partir_de, pessoa) in lideres {
            let Some(pessoa) = pessoa else { continue };
            let como =
                ComoAlterar { a_partir_de, tipo: TipoAlteracao::Mudanca, motivo: None, versao_vista: None };
            cadastros::alterar_lider(tx, autor, equipe, Some(pessoa), como)?;
        }
    }
    for (dias, nome, abrangencia) in FERIADOS_EXEMPLO {
        let f = de_json(json!({ "data": dia(hoje, *dias), "nome": nome, "abrangencia": abrangencia }))?;
        escala::criar_feriado(tx, autor, &f)?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn popular_pessoas(
    tx: &Transaction<'_>,
    autor: &str,
    sorteio: &mut Sorteio,
    quantidade: usize,
    cargos: &[String],
    equipes: &[String],
    extras: &CadastrosFicha,
    anexos: &mut Anexos<'_>,
) -> Result<usize, Erro> {
    let hoje = relogio::hoje();
    let proximo_mes = Competencia::da_data(hoje).proxima().primeiro_dia();
    let mut cpfs = HashSet::new();
    let mut piss = HashSet::new();
    let mut nomes = HashSet::new();
    let deslocamento = sorteio.ate(PRENOMES.len());
    for i in 0..quantidade {
        let r = roteiro(i);
        let prenome = PRENOMES[(i + deslocamento) % PRENOMES.len()];
        let mut nome = format!("{prenome} {}", SOBRENOMES[sorteio.ate(SOBRENOMES.len())]);
        while !nomes.insert(nome.clone()) {
            nome = format!("{nome} {}", SOBRENOMES[sorteio.ate(SOBRENOMES.len())]);
        }
        let equipe = equipes[sorteio.ate(equipes.len())].clone();
        let admissao = match i {
            // Admissões recentes: experiência vencendo e experiência prorrogada.
            15 => hoje - time::Duration::days(40),
            16 => hoje - time::Duration::days(60),
            _ => sorteio.data(2019, 6),
        };
        let plantao = |v: &mut NovoVinculo, cargo: &str| {
            v.cargo_id = Some(cargo.to_string());
            v.tipo_escala = Some(TipoEscala::Plantao12x36);
            v.equipe_id = Some(equipe.clone());
        };
        let mut v = match r {
            Roteiro::Externo => vinculo(TipoVinculo::ExternoExtra, None),
            Roteiro::Contrato => {
                let mut v = vinculo(TipoVinculo::Contrato, Some(admissao));
                v.especialidade = Some(if i % 2 == 0 { "Fisioterapia" } else { "Nutrição" }.into());
                v
            }
            Roteiro::Informal => {
                let mut v = vinculo(TipoVinculo::Informal, Some(admissao));
                v.cargo_id = Some(cargos[2 + i % 2].clone());
                v.tipo_escala = Some(TipoEscala::Expediente5x2);
                v
            }
            Roteiro::Expediente => {
                let mut v = vinculo(TipoVinculo::Clt, Some(admissao));
                v.cargo_id = Some(cargos[2 + i % 2].clone());
                v.tipo_escala = Some(TipoEscala::Expediente5x2);
                v
            }
            Roteiro::Readmitida => {
                let mut v = vinculo(
                    TipoVinculo::Clt,
                    Some(Date::from_calendar_date(2019, Month::February, 1).expect("data fixa")),
                );
                plantao(&mut v, &cargos[0]);
                v
            }
            Roteiro::Legado => {
                let mut v = vinculo(
                    TipoVinculo::Clt,
                    Some(Date::from_calendar_date(2018, Month::April, 2).expect("data fixa")),
                );
                plantao(&mut v, &cargos[0]);
                v
            }
            Roteiro::Desligada | Roteiro::Plantao => {
                let mut v = vinculo(TipoVinculo::Clt, Some(admissao));
                plantao(&mut v, &cargos[usize::from(i % 4 == 1)]);
                v
            }
        };
        if i == 13 {
            v.salario_individual_centavos = Some(235_000);
        }
        completar_vinculo(&mut v, sorteio, cargos, extras, admissao, i);
        let externo = r == Roteiro::Externo;
        let nova = NovaPessoa {
            nome: nome.clone(),
            nome_social: None,
            apelido: (i % 7 == 3).then(|| prenome.to_string()),
            cpf: (!externo && i % 5 != 4).then(|| sorteio.cpf(&mut cpfs).digitos().to_string()),
            telefone: (i % 9 != 8 || externo).then(|| sorteio.telefone()),
            email: (i % 3 == 0)
                .then(|| format!("{}.{i}@exemplo.invalid", sem_acento(&prenome.to_lowercase()))),
            nascimento: Some(formatar_data(sorteio.data(1962, 38))),
            pix_chave: externo.then(|| format!("chave-ficticia-{i}@exemplo.invalid")),
            vinculo: v,
        };
        let criado = pessoas::criar(tx, autor, &nova, "sintetico")?;
        let vid = criado.vinculo_id.clone();
        let mut vinculo_atual = (vid.clone(), admissao);

        // Dados bancários fictícios para parte das pessoas.
        if i % 4 == 2 {
            let mut versao = 1;
            for (campo, valor) in [
                (CampoPessoa::Banco, "Banco Fictício de Exemplo".to_string()),
                (CampoPessoa::Agencia, format!("{:04}", sorteio.ate(10_000))),
                (CampoPessoa::Conta, format!("{:05}-{}", sorteio.ate(100_000), sorteio.ate(10))),
            ] {
                let a = AlteracaoCampo { campo, valor: Some(ValorCampo::Texto(valor)), versao };
                versao = pessoas::alterar_campo(tx, autor, &criado.id, &a)?.versao;
            }
        }

        match r {
            Roteiro::Readmitida => {
                let fim = Desligamento {
                    data: Some("2021-06-30".into()),
                    desconhecida: false,
                    motivo: Some(MOTIVOS_DESLIGAMENTO[0].into()),
                    ultima_informacao: None,
                };
                pessoas::desligar(tx, autor, &vid, &fim, "sintetico")?;
                let readmissao = Date::from_calendar_date(2024, Month::March, 1).expect("data fixa");
                let mut novo = vinculo(TipoVinculo::Clt, Some(readmissao));
                plantao(&mut novo, &cargos[1]);
                completar_vinculo(&mut novo, sorteio, cargos, extras, readmissao, i);
                let r2 = pessoas::readmitir(
                    tx,
                    autor,
                    &criado.id,
                    &Readmissao { vinculo: novo, encerrar_anterior: None },
                    "sintetico",
                )?;
                vinculo_atual = (r2.vinculo_id, readmissao);
            }
            Roteiro::Legado => {
                let mudanca = Date::from_calendar_date(2020, Month::January, 1).expect("data fixa");
                mudar(
                    tx,
                    autor,
                    &vid,
                    ValorVinculo::Cargo(Some((cargos[1].clone(), false))),
                    mudanca,
                    TipoAlteracao::Mudanca,
                    None,
                )?;
                let fim =
                    Desligamento { data: None, desconhecida: true, motivo: None, ultima_informacao: None };
                pessoas::desligar(tx, autor, &vid, &fim, "sintetico")?;
            }
            Roteiro::Desligada => {
                let ultimo = admissao + time::Duration::days(300 + sorteio.ate(500) as i64);
                let ultimo = ultimo.min(hoje - time::Duration::days(1));
                let fim = Desligamento {
                    data: Some(formatar_data(ultimo)),
                    desconhecida: false,
                    motivo: Some(MOTIVOS_DESLIGAMENTO[i % MOTIVOS_DESLIGAMENTO.len()].into()),
                    ultima_informacao: None,
                };
                pessoas::desligar(tx, autor, &vid, &fim, "sintetico")?;
            }
            Roteiro::Plantao => {
                // Promoção a técnico um tempo depois da admissão.
                let promocao = admissao + time::Duration::days(200 + sorteio.ate(400) as i64);
                if i % 4 == 0 && promocao < hoje {
                    mudar(
                        tx,
                        autor,
                        &vid,
                        ValorVinculo::Cargo(Some((cargos[1].clone(), false))),
                        promocao,
                        TipoAlteracao::Mudanca,
                        None,
                    )?;
                }
                // Equipe cadastrada errada desde o início: correção no lugar.
                if i % 5 == 0 {
                    let outra =
                        equipes.iter().find(|e| **e != equipe).expect("há mais de uma equipe").clone();
                    let valor = ValorVinculo::Escala(Some((TipoEscala::Plantao12x36, Some(outra), None)));
                    mudar(
                        tx,
                        autor,
                        &vid,
                        valor,
                        admissao,
                        TipoAlteracao::Correcao,
                        Some("Equipe digitada errada"),
                    )?;
                }
                // Troca de equipe agendada para o mês que vem.
                if i == 14 || i % 8 == 7 {
                    let outra =
                        equipes.iter().rev().find(|e| **e != equipe).expect("há mais de uma equipe").clone();
                    let valor = ValorVinculo::Escala(Some((TipoEscala::Plantao12x36, Some(outra), None)));
                    // Com quatro equipes, a "última diferente" nunca é a mesma que a correção escolheu.
                    mudar(tx, autor, &vid, valor, proximo_mes, TipoAlteracao::Mudanca, None)?;
                }
            }
            _ => {}
        }

        let ctx = PessoaGerada {
            pessoa_id: &criado.id,
            vinculo_id: &vinculo_atual.0,
            admissao: vinculo_atual.1,
            i,
            externo,
            clt: matches!(
                r,
                Roteiro::Readmitida
                    | Roteiro::Legado
                    | Roteiro::Desligada
                    | Roteiro::Plantao
                    | Roteiro::Expediente
            ),
            ativo: matches!(r, Roteiro::Readmitida | Roteiro::Plantao | Roteiro::Expediente),
            nome: &nome,
        };
        completar_ficha(tx, autor, sorteio, &ctx, &mut cpfs, &mut piss, anexos)?;
    }
    Ok(quantidade)
}

// =============================================================================================
// Ficha completa (F1, fatia 1b)
// =============================================================================================

/// Departamentos na ordem de [`CARGOS`] (o contrato e o externo ficam sem departamento).
const DEPARTAMENTOS: &[&str] =
    &["Cuidados", "Enfermagem", "Limpeza e conservação", "Cozinha", "Administração"];
/// Departamento de cada cargo de [`CARGOS`], por índice em [`DEPARTAMENTOS`].
const DEPARTAMENTO_DO_CARGO: &[usize] = &[0, 1, 2, 3, 1];

// Tipos de ocorrência e categorias de documento semeados na 0007.
const TIPO_FERIAS: &str = "01a25104-d180-7000-8000-000000000000";
const TIPO_DOENCA: &str = "01a25104-d181-7001-8001-000000000001";
const TIPO_PATERNIDADE: &str = "01a25104-d184-7004-8004-000000000004";
const TIPO_OUTRO: &str = "01a25104-d186-7006-8006-000000000006";
const CAT_IDENTIDADE: &str = "01a25104-d187-7007-8007-000000000007";
const CAT_ASO: &str = "01a25104-d189-7009-8009-000000000009";
const CAT_CONTRATO: &str = "01a25104-d18a-700a-800a-00000000000a";
const CAT_FERIAS: &str = "01a25104-d18b-700b-800b-00000000000b";
const CAT_AFASTAMENTO: &str = "01a25104-d18c-700c-800c-00000000000c";
const CAT_OUTROS: &str = "01a25104-d18e-700e-800e-00000000000e";

struct CadastrosFicha {
    /// Ids na ordem de [`DEPARTAMENTOS`].
    departamentos: Vec<String>,
    sindicato: String,
}

fn popular_cadastros_ficha(tx: &Transaction<'_>, autor: &str) -> Result<CadastrosFicha, Erro> {
    let mut departamentos = Vec::new();
    for nome in DEPARTAMENTOS {
        departamentos.push(cadastros::criar_departamento(tx, autor, &de_json(json!({ "nome": nome }))?)?);
    }
    // Sem CNPJ: nenhum número de entidade real fica gravado.
    let sindicato = cadastros::criar_sindicato(
        tx,
        autor,
        &de_json(json!({ "nome": "Sindicato Fictício dos Trabalhadores de Exemplo" }))?,
    )?;
    Ok(CadastrosFicha { departamentos, sindicato })
}

/// Departamento pelo cargo; sindicato, ASO e primeiro emprego no CLT; início das atividades
/// diferente da admissão em parte dos casos.
fn completar_vinculo(
    v: &mut NovoVinculo,
    sorteio: &mut Sorteio,
    cargos: &[String],
    extras: &CadastrosFicha,
    admissao: Date,
    i: usize,
) {
    if let Some(c) = v.cargo_id.as_ref().and_then(|c| cargos.iter().position(|x| x == c)) {
        v.departamento_id = Some(extras.departamentos[DEPARTAMENTO_DO_CARGO[c]].clone());
    }
    if v.inicio.is_none() {
        return;
    }
    if v.tipo == TipoVinculo::Clt {
        v.sindicato_id = Some(extras.sindicato.clone());
        v.aso_data = Some(formatar_data(admissao - time::Duration::days(3)));
        v.primeiro_emprego = Some(sorteio.ate(5) == 0);
    }
    if i % 7 == 2 {
        v.inicio_atividades = Some(formatar_data(admissao + time::Duration::days(2)));
    }
}

/// O que [`completar_ficha`] precisa saber da pessoa já criada.
struct PessoaGerada<'a> {
    pessoa_id: &'a str,
    /// O vínculo atual (na readmitida, o segundo).
    vinculo_id: &'a str,
    admissao: Date,
    i: usize,
    externo: bool,
    clt: bool,
    /// Vínculo aberto hoje.
    ativo: bool,
    nome: &'a str,
}

/// Anexos fictícios: o armazém (opcional) e quantos documentos foram criados.
struct Anexos<'a> {
    blobs: Option<&'a ArmazemBlobs>,
    criados: usize,
}

impl Sorteio {
    fn digitos(&mut self, n: usize) -> String {
        let mut s: String = (0..n).map(|_| char::from(b'0' + self.ate(10) as u8)).collect();
        if s.starts_with('0') {
            s.replace_range(0..1, "1");
        }
        s
    }

    /// PIS/PASEP com dígito verificador válido, sorteado agora (nunca escrito no código).
    fn pis(&mut self, usados: &mut HashSet<String>) -> Pis {
        loop {
            let mut base = [0u8; 10];
            for d in &mut base {
                *d = self.ate(10) as u8;
            }
            if let Some(p) = Pis::de_base(base)
                && usados.insert(p.digitos().to_string())
            {
                return p;
            }
        }
    }
}

/// Grava os campos da pessoa um a um, como a interface faria (auditoria e versão).
fn gravar_campos(
    tx: &Transaction<'_>,
    autor: &str,
    pessoa_id: &str,
    campos: Vec<(&str, serde_json::Value)>,
) -> Result<(), Erro> {
    let mut versao: i64 =
        tx.query_row("SELECT versao FROM pessoa WHERE id = ?1", [pessoa_id], |r| r.get(0))?;
    for (campo, valor) in campos {
        let a: AlteracaoCampo = de_json(json!({ "campo": campo, "valor": valor, "versao": versao }))?;
        versao = pessoas::alterar_campo(tx, autor, pessoa_id, &a)?.versao;
    }
    Ok(())
}

fn codigo(itens: &[ItemLista], n: usize) -> &'static str {
    itens[n % itens.len()].codigo
}

fn dia(d: Date, dias: i64) -> String {
    formatar_data(d + time::Duration::days(dias))
}

/// Campos novos, contatos, dependentes, experiência, benefícios, férias, afastamentos e
/// documentos. Nenhum cálculo de regra trabalhista: só registro de dados (as regras de
/// experiência, férias e contribuição sindical estão pendentes em DECISOES).
fn completar_ficha(
    tx: &Transaction<'_>,
    autor: &str,
    sorteio: &mut Sorteio,
    p: &PessoaGerada<'_>,
    cpfs: &mut HashSet<String>,
    piss: &mut HashSet<String>,
    anexos: &mut Anexos<'_>,
) -> Result<(), Erro> {
    let i = p.i;
    let hoje = relogio::hoje();
    let vis = pessoas::Visibilidade::de(Papel::Direcao);
    let uf = Uf::itens();
    let sobrenome = p.nome.split_once(' ').map_or("Exemplo", |(_, s)| s);

    // ---------- campos da pessoa ----------
    let mut campos = vec![
        ("nacionalidade", json!("Brasileira")),
        ("escolaridade", json!(codigo(&Escolaridade::itens(), i * 5 + 4))),
    ];
    if !p.externo {
        let mesmo = i.is_multiple_of(2);
        campos.extend([
            ("genero", json!(codigo(&zeris_dominio::ficha::Genero::itens(), i))),
            ("estado_civil", json!(codigo(&EstadoCivil::itens(), i / 2))),
            ("nome_mae", json!(format!("Mãe Fictícia {sobrenome}"))),
            ("nascimento_pais", json!("Brasil")),
            ("nascimento_uf", json!(codigo(&uf, i * 7))),
            ("nascimento_cidade", json!("Cidade Fictícia de Exemplo")),
            ("rg_orgao", json!("Órgão Fictício")),
            ("rg_uf", json!(codigo(&uf, i * 7))),
            ("cep", json!(format!("00000{:03}", i))),
            ("logradouro", json!("Rua Fictícia de Exemplo")),
            ("endereco_numero", json!(format!("{}", 10 + i))),
            ("bairro", json!("Bairro de Teste")),
            ("cidade", json!("Cidade Fictícia de Exemplo")),
            ("uf", json!(codigo(&uf, i * 7))),
            ("whatsapp_mesmo_telefone", json!(mesmo)),
        ]);
        if !mesmo {
            campos.push(("whatsapp", json!(sorteio.telefone())));
        }
        if i % 5 != 4 {
            campos.push(("pis", json!(sorteio.pis(piss).digitos())));
            campos.push(("ctps_numero", json!(sorteio.digitos(7))));
            campos.push(("ctps_serie", json!(sorteio.digitos(4))));
            campos.push(("ctps_uf", json!(codigo(&uf, i * 7))));
        }
        if i.is_multiple_of(3) {
            campos.push(("cor_raca", json!(codigo(&CorRaca::itens(), i / 3))));
        }
        if i.is_multiple_of(4) {
            campos.push(("cnh_numero", json!(sorteio.digitos(11))));
            campos.push(("cnh_categoria", json!(codigo(&CategoriaCnh::itens(), 1 + i / 4))));
        }
        if i == 11 {
            campos.push(("pcd", json!(true)));
            campos.push(("pcd_tipo", json!("Deficiência fictícia de exemplo")));
        }
        if matches!(i, 8 | 9) {
            campos.push(("registro_conselho", json!("Conselho Fictício")));
            campos.push(("registro_numero", json!(sorteio.digitos(6))));
            campos.push(("registro_uf", json!(codigo(&uf, i))));
        }
    }
    gravar_campos(tx, autor, p.pessoa_id, campos)?;
    if p.externo {
        return Ok(());
    }

    // ---------- contatos de emergência e dependentes ----------
    let relacoes = ["Irmã(o)", "Mãe", "Cônjuge", "Amiga(o)"];
    for k in 0..(1 + usize::from(i.is_multiple_of(3))) {
        let d = de_json(json!({
            "nome": format!("Contato {} {sobrenome}", ["Um", "Dois"][k]),
            "relacao": relacoes[(i + k) % relacoes.len()],
            "celular": sorteio.telefone(),
            "ordem": k + 1,
        }))?;
        ficha::criar_contato(tx, autor, p.pessoa_id, &d)?;
    }
    if i % 4 == 1 || i % 4 == 3 {
        let nascimento = formatar_data(sorteio.data(2008, 16));
        let cpf = (!i.is_multiple_of(3)).then(|| sorteio.cpf(cpfs).digitos().to_string());
        let d = de_json(json!({
            "nome": format!("Filha(o) {sobrenome}"), "relacao": "filho",
            "data_nascimento": nascimento, "cpf": cpf,
        }))?;
        ficha::criar_dependente(tx, autor, p.pessoa_id, &d)?;
        if i % 8 == 3 {
            let d = de_json(json!({ "nome": format!("Cônjuge {sobrenome}"), "relacao": "conjuge" }))?;
            ficha::criar_dependente(tx, autor, p.pessoa_id, &d)?;
        }
    }

    // ---------- experiência, benefícios, férias e afastamentos (CLT aberto) ----------
    let mut ferias_id = None;
    let mut atestado_de = None;
    if p.clt && p.ativo {
        // 45 dias e prorrogação até 90: só dados de exemplo; os limites legais estão pendentes.
        if i == 15 || i == 16 || i.is_multiple_of(3) {
            let d = de_json(json!({ "inicio": formatar_data(p.admissao), "duracao_dias": 45 }))?;
            ficha::definir_experiencia(tx, autor, p.vinculo_id, &d)?;
            if i != 15 {
                let d = de_json(json!({
                    "data_prorrogacao": dia(p.admissao, 40), "novo_termino": dia(p.admissao, 89),
                    "observacao": "Prorrogação fictícia",
                }))?;
                ficha::prorrogar(tx, autor, p.vinculo_id, &d)?;
            }
        }
        let vt = de_json(
            json!({ "tipo": "vt", "modalidade": "Ida e volta", "quantidade": 2, "inicio": formatar_data(p.admissao) }),
        )?;
        ficha::criar_beneficio(tx, autor, p.vinculo_id, &vt)?;
        if i.is_multiple_of(2) {
            let va = de_json(
                json!({ "tipo": "va", "descricao": "Cartão fictício", "inicio": formatar_data(p.admissao) }),
            )?;
            ficha::criar_beneficio(tx, autor, p.vinculo_id, &va)?;
        }
        // Adicionais: só registro; o cálculo fica para a F3. Parâmetros em texto livre.
        let admissao = formatar_data(p.admissao);
        if i.is_multiple_of(3) {
            let d = de_json(json!({
                "tipo": "insalubridade", "parametros": "Grau informado pela casa (exemplo)", "inicio": admissao,
            }))?;
            ficha::criar_adicional(tx, autor, p.vinculo_id, &d)?;
            // Mudança do registro em 2026: a linha aberta fecha sozinha na data da nova.
            let mudanca = Date::from_calendar_date(2026, Month::January, 1).expect("data fixa");
            if i.is_multiple_of(6) && p.admissao < mudanca {
                let d = de_json(json!({
                    "tipo": "insalubridade", "parametros": "Grau revisto (exemplo)", "inicio": "2026-01-01",
                    "observacao": "Laudo fictício",
                }))?;
                ficha::criar_adicional(tx, autor, p.vinculo_id, &d)?;
            }
        }
        if i % 4 == 1 {
            let d = de_json(json!({
                "tipo": "salario_familia", "observacao": "Dependentes conforme a ficha (exemplo)", "inicio": admissao,
            }))?;
            ficha::criar_adicional(tx, autor, p.vinculo_id, &d)?;
        }
        if i % 5 == 2 {
            let d = de_json(json!({ "tipo": "adiantamento", "inicio": admissao }))?;
            ficha::criar_adicional(tx, autor, p.vinculo_id, &d)?;
        }
        // Férias de 30 dias já gozadas (sem período aquisitivo: o cálculo está pendente).
        let inicio_ferias = hoje - time::Duration::days(120 + 7 * i as i64);
        if inicio_ferias - time::Duration::days(365) > p.admissao {
            let d = de_json(json!({
                "tipo_id": TIPO_FERIAS, "inicio": formatar_data(inicio_ferias), "fim": dia(inicio_ferias, 29),
                "ferias": { "dias": 30, "abono_pecuniario": false },
            }))?;
            ferias_id = Some(ocorrencias::criar(tx, autor, vis, p.vinculo_id, &d)?.id);
        }
        let afastamento = match i {
            17 => Some((TIPO_DOENCA, hoje - time::Duration::days(5), None, "Afastamento fictício em curso")),
            19 => Some((TIPO_PATERNIDADE, hoje - time::Duration::days(400), Some(4), "Licença fictícia")),
            20 => Some((TIPO_OUTRO, hoje - time::Duration::days(30), Some(2), "Afastamento fictício")),
            _ => None,
        };
        if let Some((tipo, inicio, dias, obs)) = afastamento
            && inicio > p.admissao
        {
            let d = de_json(json!({
                "tipo_id": tipo, "inicio": formatar_data(inicio),
                "fim": dias.map(|n: i64| dia(inicio, n)), "observacao": obs,
            }))?;
            let id = ocorrencias::criar(tx, autor, vis, p.vinculo_id, &d)?.id;
            if tipo == TIPO_DOENCA {
                atestado_de = Some((id, inicio));
            }
        }
    }

    // ---------- documentos (PDF e PNG gerados agora) ----------
    let Some(blobs) = anexos.blobs else {
        return Ok(());
    };
    let mut doc =
        |categoria: &str, titulo: String, arquivo: Vec<u8>, nome: &str, extra: serde_json::Value| {
            let blob = blobs
                .gravar(arquivo.as_slice())
                .map_err(|e| Erro::interno(format!("blob sintético: {e}")))?;
            documentos::registrar_envio(tx, autor, vis, &blob)?;
            let mut corpo = json!({
                "categoria_id": categoria, "titulo": titulo, "arquivo_sha256": blob.sha256,
                "nome_original": nome,
            });
            if let (Some(c), Some(e)) = (corpo.as_object_mut(), extra.as_object()) {
                c.extend(e.clone());
            }
            let id = documentos::criar(tx, autor, vis, p.pessoa_id, &de_json(corpo)?, None)?.id;
            anexos.criados += 1;
            Ok::<_, Erro>(id)
        };
    doc(
        CAT_IDENTIDADE,
        "Documento de identidade (fictício)".into(),
        png_sintetico(i),
        "identidade.png",
        json!({}),
    )?;
    if p.clt {
        let aso = p.admissao - time::Duration::days(3);
        // Metade com o ASO vencido, para a pendência aparecer.
        let validade = if i.is_multiple_of(2) {
            hoje + time::Duration::days(200)
        } else {
            hoje - time::Duration::days(30)
        };
        doc(
            CAT_ASO,
            "ASO admissional (fictício)".into(),
            pdf_sintetico("ASO admissional", p.nome),
            "aso.pdf",
            json!({ "data_referencia": formatar_data(aso), "valido_ate": formatar_data(validade) }),
        )?;
        doc(
            CAT_CONTRATO,
            "Contrato de trabalho (fictício)".into(),
            pdf_sintetico("Contrato de trabalho", p.nome),
            "contrato.pdf",
            json!({ "data_referencia": formatar_data(p.admissao),
                    "ligacoes": [{ "alvo_tipo": "vinculo", "alvo_id": p.vinculo_id }] }),
        )?;
    }
    if let Some(id) = ferias_id {
        doc(
            CAT_FERIAS,
            "Aviso de férias (fictício)".into(),
            pdf_sintetico("Aviso de ferias", p.nome),
            "aviso-ferias.pdf",
            json!({ "ligacoes": [{ "alvo_tipo": "ocorrencia", "alvo_id": id }] }),
        )?;
    }
    if let Some((id, inicio)) = atestado_de {
        doc(
            CAT_AFASTAMENTO,
            "Atestado médico (fictício)".into(),
            pdf_sintetico("Atestado medico", p.nome),
            "atestado.pdf",
            json!({ "data_referencia": formatar_data(inicio),
                    "ligacoes": [{ "alvo_tipo": "ocorrencia", "alvo_id": id }] }),
        )?;
    }
    if i == 20 {
        let id = doc(
            CAT_OUTROS,
            "Comprovante enviado por engano (fictício)".into(),
            pdf_sintetico("Comprovante", p.nome),
            "comprovante.pdf",
            json!({}),
        )?;
        documentos::mover_lixeira(tx, autor, vis, &id, 1, true)?;
    }
    Ok(())
}

/// PDF de uma página com o aviso de documento fictício (só ASCII no texto).
fn pdf_sintetico(titulo: &str, nome: &str) -> Vec<u8> {
    let ascii = |s: &str| -> String {
        sem_acento(s).chars().filter(|c| c.is_ascii_alphanumeric() || " -.,".contains(*c)).collect()
    };
    let texto = format!(
        "BT /F1 18 Tf 72 720 Td ({}) Tj 0 -28 Td /F1 12 Tf (Pessoa: {}) Tj 0 -20 Td \
         (DOCUMENTO FICTICIO - gerado para desenvolvimento do ZERIS) Tj ET",
        ascii(titulo),
        ascii(nome)
    );
    let objetos = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R \
         /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_string(),
        format!("<< /Length {} >>\nstream\n{texto}\nendstream", texto.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    let mut pdf = b"%PDF-1.4\n".to_vec();
    let mut posicoes = Vec::new();
    for (n, o) in objetos.iter().enumerate() {
        posicoes.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n{o}\nendobj\n", n + 1).as_bytes());
    }
    let xref = pdf.len();
    let mut tabela = format!("xref\n0 {}\n0000000000 65535 f \n", objetos.len() + 1);
    for p in posicoes {
        tabela.push_str(&format!("{p:010} 00000 n \n"));
    }
    pdf.extend_from_slice(tabela.as_bytes());
    pdf.extend_from_slice(
        format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objetos.len() + 1)
            .as_bytes(),
    );
    pdf
}

/// PNG de um "cartão" listrado, diferente para cada pessoa (sem foto nem dado de ninguém).
fn png_sintetico(semente: usize) -> Vec<u8> {
    let matiz = (semente * 47 % 200) as u8;
    let img = image::RgbImage::from_fn(240, 150, |x, y| {
        if y < 30 {
            image::Rgb([40, 60 + matiz / 2, 120])
        } else if (x / 12 + y / 12) % 2 == 0 {
            image::Rgb([235, 235, 225])
        } else {
            image::Rgb([215, 220, 200 + matiz / 8])
        }
    });
    let mut bytes = Vec::new();
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
        .expect("PNG em memória");
    bytes
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn sorteio_e_reprodutivel() {
        let mut a = Sorteio(7);
        let mut b = Sorteio(7);
        let va: Vec<u64> = (0..5).map(|_| a.proximo()).collect();
        let vb: Vec<u64> = (0..5).map(|_| b.proximo()).collect();
        assert_eq!(va, vb);
        assert!(Sorteio(7).ate(3) < 3);
    }

    #[test]
    fn nomes_sao_claramente_ficticios() {
        // Todo nome gerado leva um sobrenome que denuncia a ficção.
        for s in SOBRENOMES {
            assert!(
                ["Exemplo", "Teste", "Demonstração", "Protótipo", "Amostra", "Ensaio"]
                    .iter()
                    .any(|m| s.contains(m))
            );
        }
        assert_eq!(sem_acento("joão"), "joao");
        assert_eq!(sem_acento("lívia"), "livia");
    }
}
