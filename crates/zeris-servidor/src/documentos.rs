//! Documentos da pessoa (arquitetura §9, ADR 0003), antecipados da fatia 3 na 1b (D29).
//!
//! O envio tem dois passos:
//! 1. `POST /arquivos` grava os bytes pelo protocolo do ADR 0003 (bytes mágicos, fsync,
//!    rename) e devolve o SHA-256; o arquivo fica reservado a quem enviou por 24 h
//!    (`arquivo_enviado`);
//! 2. criar o documento (ou uma versão nova) consome essa reserva, na mesma transação que grava
//!    a linha do documento e a auditoria.
//!
//! Sensibilidade: a classe vem da categoria e pode ser elevada, nunca rebaixada para `geral`
//! quando a categoria não é `geral`. Quem não vê a classe não recebe o documento. Abrir ou
//! baixar um documento de classe diferente de `geral` grava em `acesso_sensivel`.

use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::Date;
use zeris_dominio::{ClasseSensibilidade, formatar_data};

use crate::blobs::BlobGravado;
use crate::erro::Erro;
use crate::ficha::{IdCriado, auditar, classe_bd, conferir_versao};
use crate::pessoas::{Visibilidade, data_opcional, opcional};
use crate::relogio;

/// Tipos aceitos nos documentos. HEIC entra na fatia 3 (foto do celular): o documento existe,
/// mas sem prévia nem PDF derivado, porque o servidor não tem decodificador de HEIC.
pub const MIMES_DOCUMENTO: [&str; 6] = [
    "application/pdf",
    "image/jpeg",
    "image/png",
    "image/webp",
    "image/heic",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
];

/// Imagens que o servidor decodifica (com limites) para gerar o PDF derivado.
pub const MIMES_PAGINA_DECODIFICAVEL: [&str; 3] = ["image/jpeg", "image/png", "image/webp"];

/// Por quanto tempo um arquivo enviado e ainda não ligado fica reservado.
const HORAS_RESERVA: i64 = 24;

// =============================================================================================
// Categorias
// =============================================================================================

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct CategoriaVista {
    pub id: String,
    pub nome: String,
    pub classe_sensibilidade: ClasseSensibilidade,
    pub exige_validade: bool,
    /// Preenchida pelo usuário depois de orientação jurídica ou contábil; nunca por padrão.
    pub retencao: Option<String>,
    pub ordem: i64,
    pub ativa: bool,
    pub em_uso: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovaCategoria {
    pub nome: String,
    pub classe_sensibilidade: ClasseSensibilidade,
    #[serde(default)]
    pub exige_validade: bool,
    #[serde(default)]
    pub retencao: Option<String>,
    #[serde(default)]
    pub ordem: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, utoipa::ToSchema)]
pub struct AlteracaoCategoria {
    #[serde(default)]
    pub nome: Option<String>,
    /// Vale para documentos novos; os já gravados mantêm a classe deles.
    #[serde(default)]
    pub classe_sensibilidade: Option<ClasseSensibilidade>,
    #[serde(default)]
    pub exige_validade: Option<bool>,
    /// Texto vazio apaga.
    #[serde(default)]
    pub retencao: Option<String>,
    #[serde(default)]
    pub ordem: Option<i64>,
    #[serde(default)]
    pub ativa: Option<bool>,
}

pub fn listar_categorias(conn: &Connection) -> Result<Vec<CategoriaVista>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT c.id, c.nome, c.classe_sensibilidade, c.exige_validade, c.retencao, c.ordem, c.ativa,
                (SELECT count(*) FROM documento WHERE categoria_id = c.id)
         FROM documento_categoria c ORDER BY c.ordem, c.nome COLLATE NOCASE",
    )?;
    type Bruto = (String, String, String, bool, Option<String>, i64, bool, i64);
    let brutos: Vec<Bruto> = stmt
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
        })?
        .collect::<Result<_, _>>()?;
    brutos
        .into_iter()
        .map(|(id, nome, classe, exige_validade, retencao, ordem, ativa, em_uso)| {
            Ok(CategoriaVista {
                id,
                nome,
                classe_sensibilidade: classe_bd(&classe)?,
                exige_validade,
                retencao,
                ordem,
                ativa,
                em_uso,
            })
        })
        .collect()
}

pub fn categoria(conn: &Connection, id: &str) -> Result<CategoriaVista, Erro> {
    listar_categorias(conn)?.into_iter().find(|c| c.id == id).ok_or(Erro::NaoEncontrado)
}

fn nome_categoria(nome: &str) -> Result<String, Erro> {
    opcional(Some(nome), 80, "nome da categoria")?
        .ok_or_else(|| Erro::Invalido("o nome da categoria é obrigatório".into()))
}

fn nome_categoria_livre(conn: &Connection, nome: &str, exceto: Option<&str>) -> Result<(), Erro> {
    let dono: Option<String> = conn
        .query_row("SELECT id FROM documento_categoria WHERE nome = ?1 COLLATE NOCASE", [nome], |r| r.get(0))
        .optional()?;
    match dono {
        Some(d) if Some(d.as_str()) != exceto => Err(Erro::ConflitoCodigo {
            codigo: "categoria_existente",
            mensagem: "já existe uma categoria com este nome".into(),
        }),
        _ => Ok(()),
    }
}

fn ordem_valida(o: i64) -> Result<i64, Erro> {
    if (0..=10_000).contains(&o) { Ok(o) } else { Err(Erro::Invalido("ordem de 0 a 10000".into())) }
}

pub fn criar_categoria(tx: &Transaction<'_>, usuario_id: &str, n: &NovaCategoria) -> Result<String, Erro> {
    let nome = nome_categoria(&n.nome)?;
    nome_categoria_livre(tx, &nome, None)?;
    let retencao = opcional(n.retencao.as_deref(), 200, "retenção")?;
    let ordem = ordem_valida(n.ordem.unwrap_or(100))?;
    let id = relogio::novo_id();
    tx.execute(
        "INSERT INTO documento_categoria (id, nome, classe_sensibilidade, exige_validade, retencao, ordem, criado_em, atualizado_em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        params![id, nome, n.classe_sensibilidade.como_str(), n.exige_validade, retencao, ordem, relogio::agora()],
    )?;
    let depois = json!({ "nome": nome, "classe_sensibilidade": n.classe_sensibilidade.como_str(),
                         "exige_validade": n.exige_validade, "retencao": retencao, "ordem": ordem });
    auditar(tx, "criacao", "documento_categoria", &id, usuario_id, None, Some(depois))?;
    Ok(id)
}

pub fn alterar_categoria(
    tx: &Transaction<'_>,
    usuario_id: &str,
    id: &str,
    a: &AlteracaoCategoria,
) -> Result<(), Erro> {
    if id == CATEGORIA_A_DEFINIR {
        return Err(Erro::Invalido("a categoria técnica \"A definir\" não pode ser alterada".into()));
    }
    let c = categoria(tx, id)?;
    let nome = a.nome.as_deref().map(nome_categoria).transpose()?.unwrap_or_else(|| c.nome.clone());
    if nome != c.nome {
        nome_categoria_livre(tx, &nome, Some(id))?;
    }
    let classe = a.classe_sensibilidade.unwrap_or(c.classe_sensibilidade);
    let exige = a.exige_validade.unwrap_or(c.exige_validade);
    let retencao = match a.retencao.as_deref() {
        Some(t) => opcional(Some(t), 200, "retenção")?,
        None => c.retencao.clone(),
    };
    let ordem = ordem_valida(a.ordem.unwrap_or(c.ordem))?;
    let ativa = a.ativa.unwrap_or(c.ativa);
    tx.execute(
        "UPDATE documento_categoria SET nome = ?2, classe_sensibilidade = ?3, exige_validade = ?4, retencao = ?5,
                ordem = ?6, ativa = ?7, atualizado_em = ?8 WHERE id = ?1",
        params![id, nome, classe.como_str(), exige, retencao, ordem, ativa, relogio::agora()],
    )?;
    auditar(
        tx,
        "mudanca",
        "documento_categoria",
        id,
        usuario_id,
        Some(json!({ "nome": c.nome, "classe_sensibilidade": c.classe_sensibilidade.como_str(),
                     "exige_validade": c.exige_validade, "retencao": c.retencao, "ordem": c.ordem, "ativa": c.ativa })),
        Some(json!({ "nome": nome, "classe_sensibilidade": classe.como_str(), "exige_validade": exige,
                     "retencao": retencao, "ordem": ordem, "ativa": ativa })),
    )?;
    Ok(())
}

// =============================================================================================
// Arquivos enviados (passo 1)
// =============================================================================================

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ArquivoEnviado {
    /// Mandar no documento novo (ou na versão nova) em até 24 h.
    pub sha256: String,
    pub tamanho: i64,
    pub mime: String,
    /// Documentos (ativos ou a classificar) que já têm este mesmo arquivo. Vazio para a Consulta.
    pub duplicata_de: Vec<RefDuplicata>,
}

/// Registra o blob (já gravado em disco) e a reserva de quem enviou.
pub fn registrar_envio(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    blob: &BlobGravado,
) -> Result<ArquivoEnviado, Erro> {
    if !MIMES_DOCUMENTO.contains(&blob.mime) {
        return Err(Erro::ImagemRecusada {
            codigo: "formato_nao_aceito",
            mensagem: "tipo de arquivo não aceito em documentos (use PDF, JPEG, PNG, WebP, HEIC ou DOCX)"
                .into(),
        });
    }
    let agora = time::OffsetDateTime::now_utc();
    let tamanho = i64::try_from(blob.tamanho).map_err(|_| Erro::interno("tamanho do arquivo"))?;
    registrar_blob(tx, blob)?;
    tx.execute(
        "INSERT INTO arquivo_enviado (sha256, usuario_id, enviado_em, expira_em) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (sha256, usuario_id) DO UPDATE SET enviado_em = excluded.enviado_em, expira_em = excluded.expira_em",
        params![
            blob.sha256,
            usuario_id,
            relogio::formatar(agora),
            relogio::formatar(agora + time::Duration::hours(HORAS_RESERVA))
        ],
    )?;
    let duplicata_de =
        if vis.documentos { duplicatas(tx, None, std::slice::from_ref(&blob.sha256))? } else { Vec::new() };
    Ok(ArquivoEnviado { sha256: blob.sha256.clone(), tamanho, mime: blob.mime.to_string(), duplicata_de })
}

/// Consome a reserva do arquivo: só quem enviou, dentro do prazo.
fn consumir_envio(tx: &Transaction<'_>, usuario_id: &str, sha256: &str) -> Result<(), Erro> {
    let expira: Option<String> = tx
        .query_row(
            "SELECT expira_em FROM arquivo_enviado WHERE sha256 = ?1 AND usuario_id = ?2",
            [sha256, usuario_id],
            |r| r.get(0),
        )
        .optional()?;
    match expira {
        Some(e) if e > relogio::agora() => {
            tx.execute(
                "DELETE FROM arquivo_enviado WHERE sha256 = ?1 AND usuario_id = ?2",
                [sha256, usuario_id],
            )?;
            Ok(())
        }
        _ => Err(Erro::ConflitoCodigo {
            codigo: "arquivo_nao_enviado",
            mensagem: "o arquivo não foi enviado por você ou a reserva de 24 h venceu; envie de novo".into(),
        }),
    }
}

// =============================================================================================
// Documentos
// =============================================================================================

/// Categoria técnica do documento ainda "a classificar" (inativa; migração 0009).
pub const CATEGORIA_A_DEFINIR: &str = "01a25104-d18f-700f-800f-00000000000f";
/// Categoria "Atestado" (migração 0009; editável).
pub const CATEGORIA_ATESTADO: &str = "01a25104-d190-7010-8010-000000000010";
/// [HIPÓTESE] Máximo de páginas (fotos) num documento.
pub const MAX_PAGINAS: usize = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EstadoDocumento {
    AClassificar,
    Ativo,
    Lixeira,
    /// Arquivo de residente ou administrativo: fora do RH. Nada é apagado.
    ForaDeEscopo,
    /// Descartado pela Direção (com motivo) ou como duplicata. Nada é apagado.
    Descartado,
}

impl EstadoDocumento {
    pub(crate) fn de_bd(estado: &str, descarte: Option<&str>) -> Self {
        match (estado, descarte) {
            ("a_classificar", _) => Self::AClassificar,
            ("lixeira", _) => Self::Lixeira,
            ("descartado", Some("fora_de_escopo")) => Self::ForaDeEscopo,
            ("descartado", _) => Self::Descartado,
            _ => Self::Ativo,
        }
    }
}

/// Por onde o documento chegou.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OrigemDocumento {
    /// Enviado pela tela, no computador.
    Upload,
    /// Foto tirada pela câmera do ZERIS.
    Celular,
    /// Compartilhado com o ZERIS por outro aplicativo do celular.
    Compartilhamento,
    ImportacaoDrive,
}

impl OrigemDocumento {
    pub fn como_str(self) -> &'static str {
        match self {
            Self::Upload => "upload",
            Self::Celular => "celular",
            Self::Compartilhamento => "compartilhamento",
            Self::ImportacaoDrive => "importacao_drive",
        }
    }

    fn de_bd(s: &str) -> Self {
        match s {
            "celular" => Self::Celular,
            "compartilhamento" => Self::Compartilhamento,
            "importacao_drive" => Self::ImportacaoDrive,
            _ => Self::Upload,
        }
    }
}

/// Grupo da fila "A classificar": a pasta de origem ou, sem ela, o meio de envio.
pub const SQL_GRUPO: &str = "coalesce(d.caminho_origem, CASE d.origem
    WHEN 'celular' THEN 'Compartilhados pelo celular' WHEN 'compartilhamento' THEN 'Compartilhados pelo celular'
    WHEN 'importacao_drive' THEN 'Importados do Drive' ELSE 'Enviados pelo computador' END)";

/// De onde veio a data sugerida que o navegador mandou (o servidor não lê EXIF).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum OrigemDataArquivo {
    /// Data da foto no EXIF, lida pelo navegador.
    Exif,
    /// Data de modificação do arquivo, lida pelo navegador.
    Arquivo,
}

impl OrigemDataArquivo {
    fn como_str(self) -> &'static str {
        match self {
            Self::Exif => "exif",
            Self::Arquivo => "arquivo",
        }
    }

    fn de_bd(s: &str) -> Option<Self> {
        match s {
            "exif" => Some(Self::Exif),
            "arquivo" => Some(Self::Arquivo),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TipoDescarte {
    ForaDeEscopo,
    Descarte,
    Duplicata,
}

impl TipoDescarte {
    pub fn como_str(self) -> &'static str {
        match self {
            Self::ForaDeEscopo => "fora_de_escopo",
            Self::Descarte => "descarte",
            Self::Duplicata => "duplicata",
        }
    }

    fn de_bd(s: &str) -> Option<Self> {
        match s {
            "fora_de_escopo" => Some(Self::ForaDeEscopo),
            "descarte" => Some(Self::Descarte),
            "duplicata" => Some(Self::Duplicata),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AlvoLigacao {
    Vinculo,
    Experiencia,
    Ocorrencia,
}

impl AlvoLigacao {
    fn como_str(self) -> &'static str {
        match self {
            Self::Vinculo => "vinculo",
            Self::Experiencia => "experiencia",
            Self::Ocorrencia => "ocorrencia",
        }
    }

    fn de_bd(s: &str) -> Option<Self> {
        match s {
            "vinculo" => Some(Self::Vinculo),
            "experiencia" => Some(Self::Experiencia),
            "ocorrencia" => Some(Self::Ocorrencia),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct VersaoDocumento {
    pub n: i64,
    pub mime: String,
    pub tamanho: i64,
    pub nome_original: Option<String>,
    pub enviado_em: String,
    pub enviado_por: Option<String>,
    /// O arquivo é o PDF gerado das páginas (regenerável); as fotos originais estão em `paginas`.
    pub derivado: bool,
}

/// Página (foto original) da versão mais nova.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PaginaDocumento {
    pub n: i64,
    pub mime: String,
    pub tamanho: i64,
    pub nome_original: Option<String>,
}

/// PDF derivado das páginas da versão mais nova.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PdfDerivado {
    /// Uma página só: o arquivo é o original.
    NaoSeAplica,
    Gerado,
    /// Há página sem decodificador (HEIC): o documento existe, sem PDF; as páginas abrem uma a uma.
    Indisponivel,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct DescarteVista {
    pub tipo: TipoDescarte,
    pub motivo: Option<String>,
    pub em: String,
    pub por: Option<String>,
}

/// Selo de backup: só destino **externo** protege (ADR 0012).
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct SeloBackup {
    pub protegido: bool,
    /// Momento (UTC) até o qual o backup externo cobre este documento.
    pub protegido_em: Option<String>,
    /// "Salvo, ainda não protegido" ou "Protegido às HH:MM".
    pub texto: String,
}

/// Outro documento (ativo ou a classificar) com o mesmo arquivo.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct RefDuplicata {
    pub documento_id: String,
    pub titulo: String,
    pub pessoa_id: Option<String>,
    pub pessoa_nome: Option<String>,
    pub categoria_nome: String,
    pub estado: EstadoDocumento,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct LigacaoDocumento {
    pub id: String,
    pub alvo_tipo: AlvoLigacao,
    pub alvo_id: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct DocumentoVista {
    pub id: String,
    /// Nulo enquanto "a classificar".
    pub pessoa_id: Option<String>,
    pub pessoa_nome: Option<String>,
    pub categoria_id: String,
    pub categoria_nome: String,
    pub titulo: String,
    pub data_referencia: Option<String>,
    pub valido_ate: Option<String>,
    /// Validade passou (comparada com hoje).
    pub vencido: bool,
    pub classe_sensibilidade: ClasseSensibilidade,
    pub estado: EstadoDocumento,
    pub origem: OrigemDocumento,
    pub caminho_origem: Option<String>,
    /// Pasta de origem ou, sem ela, o meio de envio ("Compartilhados pelo celular").
    pub grupo_origem: String,
    /// Data mandada pelo navegador no envio (EXIF ou data do arquivo).
    pub data_sugerida: Option<String>,
    pub data_sugerida_origem: Option<OrigemDataArquivo>,
    pub observacao: Option<String>,
    /// Mandar de volta nas alterações; se mudou, 409 `registro_alterado`.
    pub versao: i64,
    pub criado_em: String,
    pub criado_por: Option<String>,
    pub lixeira_em: Option<String>,
    pub descarte: Option<DescarteVista>,
    /// Da mais nova para a mais antiga.
    pub versoes: Vec<VersaoDocumento>,
    /// Páginas da versão mais nova (vazio quando é um arquivo só).
    pub paginas: Vec<PaginaDocumento>,
    pub pdf_derivado: PdfDerivado,
    pub ligacoes: Vec<LigacaoDocumento>,
    /// Outros documentos com o mesmo arquivo (vazio depois de "manter mesmo assim").
    pub duplicata_de: Vec<RefDuplicata>,
    pub duplicata_mantida: bool,
    pub selo_backup: SeloBackup,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovaLigacao {
    pub alvo_tipo: AlvoLigacao,
    pub alvo_id: String,
}

/// Arquivo já enviado por `POST /arquivos`.
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovoArquivo {
    pub sha256: String,
    #[serde(default)]
    pub nome_original: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovoDocumento {
    pub categoria_id: String,
    pub titulo: String,
    #[serde(default)]
    pub data_referencia: Option<String>,
    /// Obrigatória quando a categoria exige validade.
    #[serde(default)]
    pub valido_ate: Option<String>,
    /// Ausente = a da categoria. Pode elevar; não rebaixa para `geral`.
    #[serde(default)]
    pub classe_sensibilidade: Option<ClasseSensibilidade>,
    #[serde(default)]
    pub observacao: Option<String>,
    /// SHA-256 devolvido por `POST /arquivos` (a primeira página).
    pub arquivo_sha256: String,
    #[serde(default)]
    pub nome_original: Option<String>,
    /// "+ página": as demais fotos, em ordem. Com JPEG, PNG ou WebP, gera um PDF derivado.
    #[serde(default)]
    pub mais_paginas: Vec<NovoArquivo>,
    /// Ausente = `upload`.
    #[serde(default)]
    pub origem: Option<OrigemDocumento>,
    #[serde(default)]
    pub ligacoes: Vec<NovaLigacao>,
}

/// Primeira página seguida das demais.
fn com_paginas(sha256: &str, nome_original: Option<&String>, mais: &[NovoArquivo]) -> Vec<NovoArquivo> {
    let primeiro = NovoArquivo { sha256: sha256.to_string(), nome_original: nome_original.cloned() };
    std::iter::once(primeiro).chain(mais.iter().cloned()).collect()
}

impl NovoDocumento {
    pub fn arquivos(&self) -> Vec<NovoArquivo> {
        com_paginas(&self.arquivo_sha256, self.nome_original.as_ref(), &self.mais_paginas)
    }
}

/// Campos ausentes não mudam; texto vazio apaga (exceto o título).
#[derive(Debug, Clone, Default, Deserialize, Serialize, utoipa::ToSchema)]
pub struct AlteracaoDocumento {
    #[serde(default)]
    pub categoria_id: Option<String>,
    #[serde(default)]
    pub titulo: Option<String>,
    #[serde(default)]
    pub data_referencia: Option<String>,
    #[serde(default)]
    pub valido_ate: Option<String>,
    #[serde(default)]
    pub classe_sensibilidade: Option<ClasseSensibilidade>,
    #[serde(default)]
    pub observacao: Option<String>,
    pub versao: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovaVersaoArquivo {
    pub arquivo_sha256: String,
    #[serde(default)]
    pub nome_original: Option<String>,
    /// Demais páginas da versão nova, em ordem.
    #[serde(default)]
    pub mais_paginas: Vec<NovoArquivo>,
    pub versao: i64,
}

impl NovaVersaoArquivo {
    pub fn arquivos(&self) -> Vec<NovoArquivo> {
        com_paginas(&self.arquivo_sha256, self.nome_original.as_ref(), &self.mais_paginas)
    }
}

/// Corpo das ações sem dados (lixeira, restaurar).
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct VersaoLida {
    pub versao: i64,
}

/// Arquivo para abrir ou baixar.
pub struct ArquivoDocumento {
    pub sha256: String,
    pub mime: String,
    pub nome: String,
}

pub(crate) struct DocumentoBd {
    pub(crate) pessoa_id: Option<String>,
    pub(crate) categoria_id: String,
    pub(crate) titulo: String,
    pub(crate) data_referencia: Option<String>,
    pub(crate) valido_ate: Option<String>,
    pub(crate) classe: ClasseSensibilidade,
    pub(crate) estado: EstadoDocumento,
    pub(crate) observacao: Option<String>,
    pub(crate) versao: i64,
}

pub(crate) fn carregar(conn: &Connection, id: &str) -> Result<DocumentoBd, Erro> {
    type Bruto = (
        Option<String>,
        String,
        String,
        Option<String>,
        Option<String>,
        String,
        String,
        Option<String>,
        i64,
        Option<String>,
    );
    let b: Bruto = conn
        .query_row(
            "SELECT pessoa_id, categoria_id, titulo, data_referencia, valido_ate, classe_sensibilidade, estado,
                    observacao, versao, descarte_tipo
             FROM documento WHERE id = ?1",
            [id],
            |r| {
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
                    r.get(9)?,
                ))
            },
        )
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    Ok(DocumentoBd {
        pessoa_id: b.0,
        categoria_id: b.1,
        titulo: b.2,
        data_referencia: b.3,
        valido_ate: b.4,
        classe: classe_bd(&b.5)?,
        estado: EstadoDocumento::de_bd(&b.6, b.9.as_deref()),
        observacao: b.7,
        versao: b.8,
    })
}

/// Carrega o documento e confere se o papel vê documentos e a classe (senão, 404: não revela
/// que existe).
pub(crate) fn carregar_visivel(conn: &Connection, id: &str, vis: Visibilidade) -> Result<DocumentoBd, Erro> {
    let d = carregar(conn, id)?;
    if !vis.documentos || !vis.ve(d.classe) {
        return Err(Erro::NaoEncontrado);
    }
    Ok(d)
}

pub(crate) fn resumo(d: &DocumentoBd, categoria: &str, extra: Value) -> Value {
    let mut v = json!({
        "pessoa_id": d.pessoa_id,
        "classe": d.classe.como_str(),
        "resumo": format!("{} ({categoria})", d.titulo),
        "categoria_id": d.categoria_id,
        "titulo": d.titulo,
        "data_referencia": d.data_referencia,
        "valido_ate": d.valido_ate,
        "estado": d.estado,
        "observacao": d.observacao,
    });
    if let (Some(o), Value::Object(e)) = (v.as_object_mut(), extra) {
        o.extend(e);
    }
    v
}

/// Classe final: a pedida, ou a da categoria. Não rebaixa para `geral` categoria não geral.
pub(crate) fn classe_final(
    categoria: ClasseSensibilidade,
    pedida: Option<ClasseSensibilidade>,
) -> Result<ClasseSensibilidade, Erro> {
    let c = pedida.unwrap_or(categoria);
    if c == ClasseSensibilidade::Geral && categoria != ClasseSensibilidade::Geral {
        return Err(Erro::Invalido("a classe de um documento desta categoria não pode ser `geral`".into()));
    }
    Ok(c)
}

pub(crate) fn conferir_validade(cat: &CategoriaVista, valido_ate: Option<&str>) -> Result<(), Erro> {
    if cat.exige_validade && valido_ate.is_none() {
        return Err(Erro::Invalido(format!("a categoria {} exige a data de validade", cat.nome)));
    }
    Ok(())
}

/// Categoria escolhível (existe, ativa e não é a técnica "A definir").
pub(crate) fn categoria_escolhida(conn: &Connection, id: &str) -> Result<CategoriaVista, Erro> {
    let cat = categoria(conn, id).map_err(|e| match e {
        Erro::NaoEncontrado => Erro::Invalido("categoria inexistente".into()),
        e => e,
    })?;
    if !cat.ativa || cat.id == CATEGORIA_A_DEFINIR {
        return Err(Erro::Invalido("categoria inativa".into()));
    }
    Ok(cat)
}

/// O alvo existe e é da mesma pessoa do documento.
pub(crate) fn conferir_alvo(conn: &Connection, pessoa_id: &str, l: &NovaLigacao) -> Result<(), Erro> {
    let sql = match l.alvo_tipo {
        AlvoLigacao::Vinculo => "SELECT pessoa_id FROM vinculo WHERE id = ?1",
        AlvoLigacao::Experiencia => {
            "SELECT v.pessoa_id FROM vinculo_experiencia e JOIN vinculo v ON v.id = e.vinculo_id WHERE e.id = ?1"
        }
        AlvoLigacao::Ocorrencia => {
            "SELECT v.pessoa_id FROM ocorrencia o JOIN vinculo v ON v.id = o.vinculo_id
             WHERE o.id = ?1 AND o.excluida_em IS NULL"
        }
    };
    let dono: Option<String> = conn.query_row(sql, [&l.alvo_id], |r| r.get(0)).optional()?;
    match dono {
        Some(p) if p == pessoa_id => Ok(()),
        _ => Err(Erro::Invalido(format!("{} inexistente nesta pessoa", l.alvo_tipo.como_str()))),
    }
}

pub(crate) fn inserir_ligacao(
    tx: &Transaction<'_>,
    documento_id: &str,
    l: &NovaLigacao,
) -> Result<String, Erro> {
    let id = relogio::novo_id();
    let n = tx.execute(
        "INSERT OR IGNORE INTO documento_ligacao (id, documento_id, alvo_tipo, alvo_id, criado_em) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, documento_id, l.alvo_tipo.como_str(), l.alvo_id, relogio::agora()],
    )?;
    if n == 0 {
        return Err(Erro::ConflitoCodigo {
            codigo: "ligacao_existente",
            mensagem: "o documento já está ligado a este item".into(),
        });
    }
    Ok(id)
}

/// Linha do blob (o arquivo já está em disco).
fn registrar_blob(tx: &Transaction<'_>, blob: &BlobGravado) -> Result<(), Erro> {
    let tamanho = i64::try_from(blob.tamanho).map_err(|_| Erro::interno("tamanho do arquivo"))?;
    tx.execute(
        "INSERT OR IGNORE INTO blob (sha256, tamanho, mime, criado_em) VALUES (?1, ?2, ?3, ?4)",
        params![blob.sha256, tamanho, blob.mime, relogio::agora()],
    )?;
    Ok(())
}

/// Versão `n` com as páginas: consome a reserva de cada arquivo (só quem enviou, em 24 h).
/// Com mais de uma página, o arquivo da versão é o PDF derivado (se houver) ou a primeira.
fn inserir_versao(
    tx: &Transaction<'_>,
    usuario_id: &str,
    documento_id: &str,
    n: i64,
    arquivos: &[NovoArquivo],
    derivado: Option<&BlobGravado>,
) -> Result<(), Erro> {
    let Some(primeiro) = arquivos.first() else {
        return Err(Erro::Invalido("envie ao menos um arquivo".into()));
    };
    if arquivos.len() > MAX_PAGINAS {
        return Err(Erro::Invalido(format!("no máximo {MAX_PAGINAS} páginas por documento")));
    }
    let mut vistos = std::collections::HashSet::new();
    for a in arquivos {
        if vistos.insert(a.sha256.as_str()) {
            consumir_envio(tx, usuario_id, &a.sha256)?;
        }
    }
    let nome_primeiro = opcional(primeiro.nome_original.as_deref(), 255, "nome do arquivo")?;
    let (sha, nome, e_derivado) = match derivado.filter(|_| arquivos.len() > 1) {
        Some(b) => {
            registrar_blob(tx, b)?;
            (b.sha256.clone(), None, true)
        }
        None => (primeiro.sha256.clone(), nome_primeiro, false),
    };
    let versao_id = relogio::novo_id();
    tx.execute(
        "INSERT INTO documento_versao (id, documento_id, n, blob_sha256, nome_original, enviado_em, enviado_por, derivado)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![versao_id, documento_id, n, sha, nome, relogio::agora(), usuario_id, e_derivado],
    )?;
    if arquivos.len() > 1 {
        for (i, a) in arquivos.iter().enumerate() {
            let nome = opcional(a.nome_original.as_deref(), 255, "nome do arquivo")?;
            tx.execute(
                "INSERT INTO documento_pagina (id, versao_id, n, blob_sha256, nome_original) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![relogio::novo_id(), versao_id, i64::try_from(i + 1).unwrap_or(i64::MAX), a.sha256, nome],
            )?;
        }
    }
    Ok(())
}

pub(crate) fn existe_pessoa(conn: &Connection, id: &str) -> Result<(), Erro> {
    let ok: Option<i64> = conn
        .query_row("SELECT 1 FROM pessoa WHERE id = ?1 AND mesclada_em IS NULL", [id], |r| r.get(0))
        .optional()?;
    ok.map(|_| ()).ok_or(Erro::NaoEncontrado)
}

/// O que gravar num documento novo (sem auditoria: quem chama audita com o contexto).
pub(crate) struct Gravacao<'a> {
    pub pessoa_id: Option<&'a str>,
    pub categoria_id: &'a str,
    pub classe: ClasseSensibilidade,
    pub titulo: &'a str,
    pub data_referencia: Option<&'a str>,
    pub valido_ate: Option<&'a str>,
    pub observacao: Option<&'a str>,
    pub a_classificar: bool,
    pub origem: OrigemDocumento,
    pub caminho_origem: Option<&'a str>,
    pub data_sugerida: Option<(&'a str, OrigemDataArquivo)>,
}

pub(crate) fn gravar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    g: &Gravacao<'_>,
    arquivos: &[NovoArquivo],
    derivado: Option<&BlobGravado>,
) -> Result<String, Erro> {
    let id = relogio::novo_id();
    let agora = relogio::agora();
    tx.execute(
        "INSERT INTO documento (id, pessoa_id, categoria_id, titulo, data_referencia, valido_ate, classe_sensibilidade,
                                estado, origem, caminho_origem, observacao, data_sugerida, data_sugerida_origem,
                                criado_em, criado_por, atualizado_em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?14)",
        params![
            id,
            g.pessoa_id,
            g.categoria_id,
            g.titulo,
            g.data_referencia,
            g.valido_ate,
            g.classe.como_str(),
            if g.a_classificar { "a_classificar" } else { "ativo" },
            g.origem.como_str(),
            g.caminho_origem,
            g.observacao,
            g.data_sugerida.map(|d| d.0),
            g.data_sugerida.map(|d| d.1.como_str()),
            agora,
            usuario_id
        ],
    )?;
    inserir_versao(tx, usuario_id, &id, 1, arquivos, derivado)?;
    Ok(id)
}

pub fn criar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    pessoa_id: &str,
    n: &NovoDocumento,
    derivado: Option<&BlobGravado>,
) -> Result<IdCriado, Erro> {
    existe_pessoa(tx, pessoa_id)?;
    let cat = categoria_escolhida(tx, &n.categoria_id)?;
    let classe = classe_final(cat.classe_sensibilidade, n.classe_sensibilidade)?;
    if !vis.ve(classe) {
        return Err(Erro::Proibido);
    }
    let titulo = opcional(Some(&n.titulo), 200, "título")?
        .ok_or_else(|| Erro::Invalido("o título é obrigatório".into()))?;
    let data_referencia =
        data_opcional(n.data_referencia.as_deref(), "data de referência")?.map(formatar_data);
    let valido_ate = data_opcional(n.valido_ate.as_deref(), "validade")?.map(formatar_data);
    conferir_validade(&cat, valido_ate.as_deref())?;
    let observacao = opcional(n.observacao.as_deref(), 500, "observação")?;
    for l in &n.ligacoes {
        conferir_alvo(tx, pessoa_id, l)?;
    }
    let arquivos = n.arquivos();
    let g = Gravacao {
        pessoa_id: Some(pessoa_id),
        categoria_id: &cat.id,
        classe,
        titulo: &titulo,
        data_referencia: data_referencia.as_deref(),
        valido_ate: valido_ate.as_deref(),
        observacao: observacao.as_deref(),
        a_classificar: false,
        origem: n.origem.unwrap_or(OrigemDocumento::Upload),
        caminho_origem: None,
        data_sugerida: None,
    };
    let id = gravar(tx, usuario_id, &g, &arquivos, derivado)?;
    for l in &n.ligacoes {
        inserir_ligacao(tx, &id, l)?;
    }
    let d = carregar(tx, &id)?;
    let extra = json!({ "arquivo": n.arquivo_sha256, "paginas": arquivos.len(), "ligacoes": n.ligacoes });
    auditar(tx, "criacao", "documento", &id, usuario_id, None, Some(resumo(&d, &cat.nome, extra)))?;
    Ok(IdCriado { id })
}

/// Selo de um documento criado em `criado_em`, dado o "protegido até" dos destinos externos.
pub fn selo(protegido_ate: Option<&str>, criado_em: &str) -> SeloBackup {
    match protegido_ate {
        Some(p) if p >= criado_em => SeloBackup {
            protegido: true,
            protegido_em: Some(p.to_string()),
            texto: format!("Protegido às {}", relogio::hora_local(p).unwrap_or_default()),
        },
        _ => SeloBackup { protegido: false, protegido_em: None, texto: "Salvo, ainda não protegido".into() },
    }
}

/// Documentos ativos ou a classificar (exceto `exceto`) que já têm algum destes arquivos, como
/// versão ou como página.
pub fn duplicatas(
    conn: &Connection,
    exceto: Option<&str>,
    shas: &[String],
) -> Result<Vec<RefDuplicata>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT d.id, d.titulo, d.pessoa_id, p.nome, c.nome, d.estado, d.descarte_tipo
         FROM documento d JOIN documento_categoria c ON c.id = d.categoria_id
         LEFT JOIN pessoa p ON p.id = d.pessoa_id
         WHERE d.estado IN ('ativo', 'a_classificar') AND (?2 IS NULL OR d.id <> ?2)
           AND (d.id IN (SELECT documento_id FROM documento_versao WHERE blob_sha256 = ?1)
                OR d.id IN (SELECT v.documento_id FROM documento_pagina g
                            JOIN documento_versao v ON v.id = g.versao_id WHERE g.blob_sha256 = ?1))
         ORDER BY d.criado_em, d.id",
    )?;
    let mut saida: Vec<RefDuplicata> = Vec::new();
    for sha in shas {
        let achados = stmt
            .query_map(params![sha, exceto], |r| {
                Ok(RefDuplicata {
                    documento_id: r.get(0)?,
                    titulo: r.get(1)?,
                    pessoa_id: r.get(2)?,
                    pessoa_nome: r.get(3)?,
                    categoria_nome: r.get(4)?,
                    estado: EstadoDocumento::de_bd(
                        &r.get::<_, String>(5)?,
                        r.get::<_, Option<String>>(6)?.as_deref(),
                    ),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        for a in achados {
            if !saida.iter().any(|s| s.documento_id == a.documento_id) {
                saida.push(a);
            }
        }
    }
    Ok(saida)
}

const SELECT_VISTA: &str = "SELECT d.id, d.pessoa_id, p.nome, d.categoria_id, c.nome, d.titulo, d.data_referencia,
        d.valido_ate, d.classe_sensibilidade, d.estado, d.descarte_tipo, d.origem, d.caminho_origem, d.data_sugerida,
        d.data_sugerida_origem, d.observacao, d.versao, d.criado_em, u.nome, d.lixeira_em, d.descarte_motivo,
        d.descartado_em, ud.nome, d.duplicata_mantida, ";

const FROM_VISTA: &str = " AS grupo
     FROM documento d JOIN documento_categoria c ON c.id = d.categoria_id
     LEFT JOIN pessoa p ON p.id = d.pessoa_id
     LEFT JOIN usuario u ON u.id = d.criado_por
     LEFT JOIN usuario ud ON ud.id = d.descartado_por ";

/// Documentos com todos os detalhes. `resto` é o `WHERE … ORDER BY … LIMIT …` sobre `d`, `c`
/// e `p`. Quem não vê documentos ou a classe não recebe a linha.
pub(crate) fn vistas(
    conn: &Connection,
    vis: Visibilidade,
    resto: &str,
    parametros: &[&dyn rusqlite::ToSql],
    hoje: Date,
) -> Result<Vec<DocumentoVista>, Erro> {
    if !vis.documentos {
        return Ok(Vec::new());
    }
    let hoje = formatar_data(hoje);
    let sql = format!("{SELECT_VISTA}{SQL_GRUPO}{FROM_VISTA}{resto}");
    let mut stmt = conn.prepare(&sql)?;
    let mut saida = Vec::new();
    let mut linhas = stmt.query(parametros)?;
    while let Some(r) = linhas.next()? {
        let classe = classe_bd(&r.get::<_, String>(8)?)?;
        if !vis.ve(classe) {
            continue;
        }
        let valido_ate: Option<String> = r.get(7)?;
        let descarte_tipo: Option<String> = r.get(10)?;
        let descarte =
            match (descarte_tipo.as_deref().and_then(TipoDescarte::de_bd), r.get::<_, Option<String>>(21)?) {
                (Some(tipo), Some(em)) => {
                    Some(DescarteVista { tipo, motivo: r.get(20)?, em, por: r.get(22)? })
                }
                _ => None,
            };
        let criado_em: String = r.get(17)?;
        saida.push(DocumentoVista {
            id: r.get(0)?,
            pessoa_id: r.get(1)?,
            pessoa_nome: r.get(2)?,
            categoria_id: r.get(3)?,
            categoria_nome: r.get(4)?,
            titulo: r.get(5)?,
            data_referencia: r.get(6)?,
            vencido: valido_ate.as_deref().is_some_and(|v| v < hoje.as_str()),
            valido_ate,
            classe_sensibilidade: classe,
            estado: EstadoDocumento::de_bd(&r.get::<_, String>(9)?, descarte_tipo.as_deref()),
            origem: OrigemDocumento::de_bd(&r.get::<_, String>(11)?),
            caminho_origem: r.get(12)?,
            grupo_origem: r.get(24)?,
            data_sugerida: r.get(13)?,
            data_sugerida_origem: r
                .get::<_, Option<String>>(14)?
                .as_deref()
                .and_then(OrigemDataArquivo::de_bd),
            observacao: r.get(15)?,
            versao: r.get(16)?,
            selo_backup: selo(None, &criado_em),
            criado_em,
            criado_por: r.get(18)?,
            lixeira_em: r.get(19)?,
            descarte,
            versoes: Vec::new(),
            paginas: Vec::new(),
            pdf_derivado: PdfDerivado::NaoSeAplica,
            ligacoes: Vec::new(),
            duplicata_de: Vec::new(),
            duplicata_mantida: r.get(23)?,
        });
    }
    drop(linhas);
    let protegido_ate = crate::sistema::protecao(conn)?.protegido_ate;
    for d in &mut saida {
        d.versoes = versoes(conn, &d.id)?;
        d.paginas = paginas(conn, &d.id)?;
        d.pdf_derivado = match (d.paginas.len(), d.versoes.first()) {
            (0 | 1, _) => PdfDerivado::NaoSeAplica,
            (_, Some(v)) if v.derivado => PdfDerivado::Gerado,
            _ => PdfDerivado::Indisponivel,
        };
        d.ligacoes = ligacoes(conn, &d.id)?;
        d.selo_backup = selo(protegido_ate.as_deref(), &d.criado_em);
        if matches!(d.estado, EstadoDocumento::Ativo | EstadoDocumento::AClassificar) && !d.duplicata_mantida
        {
            d.duplicata_de = duplicatas(conn, Some(&d.id), &arquivos_atuais(conn, &d.id)?)?;
        }
    }
    Ok(saida)
}

/// Arquivos originais da versão mais nova: as páginas, ou o arquivo da versão.
pub(crate) fn arquivos_atuais(conn: &Connection, documento_id: &str) -> Result<Vec<String>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT g.blob_sha256 FROM documento_pagina g
         WHERE g.versao_id = (SELECT id FROM documento_versao WHERE documento_id = ?1 ORDER BY n DESC LIMIT 1)
         ORDER BY g.n",
    )?;
    let paginas: Vec<String> = stmt.query_map([documento_id], |r| r.get(0))?.collect::<Result<_, _>>()?;
    if !paginas.is_empty() {
        return Ok(paginas);
    }
    let unico: Option<String> = conn
        .query_row(
            "SELECT blob_sha256 FROM documento_versao WHERE documento_id = ?1 ORDER BY n DESC LIMIT 1",
            [documento_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(unico.into_iter().collect())
}

pub fn listar(
    conn: &Connection,
    vis: Visibilidade,
    pessoa_id: &str,
    lixeira: bool,
    hoje: Date,
) -> Result<Vec<DocumentoVista>, Erro> {
    existe_pessoa(conn, pessoa_id)?;
    vistas(
        conn,
        vis,
        "WHERE d.pessoa_id = ?1 AND (CASE WHEN ?2 THEN d.estado = 'lixeira' ELSE d.estado IN ('ativo', 'a_classificar') END)
         ORDER BY coalesce(d.data_referencia, substr(d.criado_em, 1, 10)) DESC, d.titulo COLLATE NOCASE",
        &[&pessoa_id, &lixeira],
        hoje,
    )
}

fn versoes(conn: &Connection, documento_id: &str) -> Result<Vec<VersaoDocumento>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT v.n, b.mime, b.tamanho, v.nome_original, v.enviado_em, u.nome, v.derivado
         FROM documento_versao v JOIN blob b ON b.sha256 = v.blob_sha256
         LEFT JOIN usuario u ON u.id = v.enviado_por
         WHERE v.documento_id = ?1 ORDER BY v.n DESC",
    )?;
    Ok(stmt
        .query_map([documento_id], |r| {
            Ok(VersaoDocumento {
                n: r.get(0)?,
                mime: r.get(1)?,
                tamanho: r.get(2)?,
                nome_original: r.get(3)?,
                enviado_em: r.get(4)?,
                enviado_por: r.get(5)?,
                derivado: r.get(6)?,
            })
        })?
        .collect::<Result<_, _>>()?)
}

fn paginas(conn: &Connection, documento_id: &str) -> Result<Vec<PaginaDocumento>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT g.n, b.mime, b.tamanho, g.nome_original FROM documento_pagina g JOIN blob b ON b.sha256 = g.blob_sha256
         WHERE g.versao_id = (SELECT id FROM documento_versao WHERE documento_id = ?1 ORDER BY n DESC LIMIT 1)
         ORDER BY g.n",
    )?;
    Ok(stmt
        .query_map([documento_id], |r| {
            Ok(PaginaDocumento {
                n: r.get(0)?,
                mime: r.get(1)?,
                tamanho: r.get(2)?,
                nome_original: r.get(3)?,
            })
        })?
        .collect::<Result<_, _>>()?)
}

fn ligacoes(conn: &Connection, documento_id: &str) -> Result<Vec<LigacaoDocumento>, Erro> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, alvo_tipo, alvo_id FROM documento_ligacao WHERE documento_id = ?1 ORDER BY criado_em",
    )?;
    let brutos: Vec<(String, String, String)> = stmt
        .query_map([documento_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    Ok(brutos
        .into_iter()
        .filter_map(|(id, tipo, alvo_id)| {
            AlvoLigacao::de_bd(&tipo).map(|alvo_tipo| LigacaoDocumento { id, alvo_tipo, alvo_id })
        })
        .collect())
}

/// Um documento, em qualquer estado (com a mesma regra de visibilidade da lista).
pub fn um(conn: &Connection, vis: Visibilidade, id: &str, hoje: Date) -> Result<DocumentoVista, Erro> {
    carregar_visivel(conn, id, vis)?;
    vistas(conn, vis, "WHERE d.id = ?1", &[&id], hoje)?.into_iter().next().ok_or(Erro::NaoEncontrado)
}

pub(crate) fn nome_da_categoria(conn: &Connection, id: &str) -> Result<String, Erro> {
    Ok(conn.query_row("SELECT nome FROM documento_categoria WHERE id = ?1", [id], |r| r.get(0))?)
}

pub fn alterar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
    a: &AlteracaoDocumento,
) -> Result<(), Erro> {
    let antes = carregar_visivel(tx, id, vis)?;
    conferir_versao(Some(a.versao), antes.versao)?;
    conferir_editavel(antes.estado, "alterar")?;
    let cat = match a.categoria_id.as_deref() {
        Some(c) if c != antes.categoria_id => categoria_escolhida(tx, c)?,
        _ => categoria(tx, &antes.categoria_id)?,
    };
    // Sem classe pedida: mantém a atual, salvo `geral` numa categoria que não é geral.
    let pedida = match a.classe_sensibilidade {
        Some(c) => c,
        None if antes.classe == ClasseSensibilidade::Geral => cat.classe_sensibilidade,
        None => antes.classe,
    };
    let classe = classe_final(cat.classe_sensibilidade, Some(pedida))?;
    if !vis.ve(classe) {
        return Err(Erro::Proibido);
    }
    let titulo = match a.titulo.as_deref() {
        Some(t) => opcional(Some(t), 200, "título")?
            .ok_or_else(|| Erro::Invalido("o título é obrigatório".into()))?,
        None => antes.titulo.clone(),
    };
    let data_referencia = match a.data_referencia.as_deref() {
        Some(t) => data_opcional(Some(t), "data de referência")?.map(formatar_data),
        None => antes.data_referencia.clone(),
    };
    let valido_ate = match a.valido_ate.as_deref() {
        Some(t) => data_opcional(Some(t), "validade")?.map(formatar_data),
        None => antes.valido_ate.clone(),
    };
    conferir_validade(&cat, valido_ate.as_deref())?;
    let observacao = match a.observacao.as_deref() {
        Some(t) => opcional(Some(t), 500, "observação")?,
        None => antes.observacao.clone(),
    };
    tx.execute(
        "UPDATE documento SET categoria_id = ?2, titulo = ?3, data_referencia = ?4, valido_ate = ?5,
                classe_sensibilidade = ?6, observacao = ?7, versao = versao + 1, atualizado_em = ?8 WHERE id = ?1",
        params![id, cat.id, titulo, data_referencia, valido_ate, classe.como_str(), observacao, relogio::agora()],
    )?;
    let cat_antes = nome_da_categoria(tx, &antes.categoria_id)?;
    let depois = carregar(tx, id)?;
    auditar(
        tx,
        "correcao",
        "documento",
        id,
        usuario_id,
        Some(resumo(&antes, &cat_antes, json!({}))),
        Some(resumo(&depois, &cat.nome, json!({}))),
    )?;
    Ok(())
}

/// Lixeira e descartados não mudam: restaure antes (o descarte não tem volta nesta fatia).
pub(crate) fn conferir_editavel(estado: EstadoDocumento, acao: &str) -> Result<(), Erro> {
    match estado {
        EstadoDocumento::Lixeira => Err(Erro::ConflitoCodigo {
            codigo: "documento_na_lixeira",
            mensagem: format!("restaure antes de {acao}"),
        }),
        EstadoDocumento::Descartado | EstadoDocumento::ForaDeEscopo => Err(Erro::ConflitoCodigo {
            codigo: "documento_descartado",
            mensagem: "o documento foi descartado ou marcado como fora de escopo".into(),
        }),
        _ => Ok(()),
    }
}

pub fn nova_versao(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
    v: &NovaVersaoArquivo,
    derivado: Option<&BlobGravado>,
) -> Result<(), Erro> {
    let d = carregar_visivel(tx, id, vis)?;
    conferir_versao(Some(v.versao), d.versao)?;
    conferir_editavel(d.estado, "enviar versão")?;
    let n: i64 = tx.query_row(
        "SELECT coalesce(max(n), 0) + 1 FROM documento_versao WHERE documento_id = ?1",
        [id],
        |r| r.get(0),
    )?;
    let arquivos = v.arquivos();
    inserir_versao(tx, usuario_id, id, n, &arquivos, derivado)?;
    tx.execute(
        "UPDATE documento SET versao = versao + 1, atualizado_em = ?2 WHERE id = ?1",
        params![id, relogio::agora()],
    )?;
    let cat = nome_da_categoria(tx, &d.categoria_id)?;
    auditar(
        tx,
        "mudanca",
        "documento",
        id,
        usuario_id,
        None,
        Some(resumo(
            &d,
            &cat,
            json!({ "resumo": format!("{} ({cat}): versão {n}", d.titulo), "arquivo": v.arquivo_sha256, "n": n,
                    "paginas": arquivos.len() }),
        )),
    )?;
    Ok(())
}

/// Lixeira (`true`) ou restaurar (`false`). Nada é apagado do armazém. Sem pessoa ou sem
/// categoria, o documento restaurado volta para "a classificar".
pub fn mover_lixeira(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
    versao: i64,
    para_lixeira: bool,
) -> Result<(), Erro> {
    let d = carregar_visivel(tx, id, vis)?;
    conferir_versao(Some(versao), d.versao)?;
    let sem_classificar = d.pessoa_id.is_none() || d.categoria_id == CATEGORIA_A_DEFINIR;
    let (de, para, acao) = if para_lixeira {
        (EstadoDocumento::Ativo, "lixeira", "exclusao_logica")
    } else if sem_classificar {
        (EstadoDocumento::Lixeira, "a_classificar", "restauracao")
    } else {
        (EstadoDocumento::Lixeira, "ativo", "restauracao")
    };
    if d.estado != de && !(para_lixeira && d.estado == EstadoDocumento::AClassificar) {
        return Err(Erro::ConflitoCodigo {
            codigo: if para_lixeira { "documento_na_lixeira" } else { "documento_fora_da_lixeira" },
            mensagem: "o documento já está nesse estado".into(),
        });
    }
    let agora = relogio::agora();
    tx.execute(
        "UPDATE documento SET estado = ?2, lixeira_em = ?3, versao = versao + 1, atualizado_em = ?4 WHERE id = ?1",
        params![id, para, para_lixeira.then_some(agora.clone()), agora],
    )?;
    let cat = nome_da_categoria(tx, &d.categoria_id)?;
    let texto = if para_lixeira { "na lixeira" } else { "restaurado" };
    auditar(
        tx,
        acao,
        "documento",
        id,
        usuario_id,
        Some(resumo(&d, &cat, json!({}))),
        Some(resumo(&d, &cat, json!({ "estado": para, "resumo": format!("{} ({cat}) {texto}", d.titulo) }))),
    )?;
    Ok(())
}

pub fn ligar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
    l: &NovaLigacao,
) -> Result<IdCriado, Erro> {
    let d = carregar_visivel(tx, id, vis)?;
    conferir_editavel(d.estado, "ligar")?;
    let pessoa = d.pessoa_id.clone().ok_or_else(|| Erro::Invalido("documento sem pessoa".into()))?;
    conferir_alvo(tx, &pessoa, l)?;
    let lig = inserir_ligacao(tx, id, l)?;
    let cat = nome_da_categoria(tx, &d.categoria_id)?;
    auditar(
        tx,
        "mudanca",
        "documento",
        id,
        usuario_id,
        None,
        Some(resumo(
            &d,
            &cat,
            json!({ "ligacao": { "id": lig, "alvo_tipo": l.alvo_tipo, "alvo_id": l.alvo_id },
            "resumo": format!("{} ({cat}) ligado a {}", d.titulo, l.alvo_tipo.como_str()) }),
        )),
    )?;
    Ok(IdCriado { id: lig })
}

pub fn desligar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    ligacao_id: &str,
) -> Result<(), Erro> {
    let (documento_id, alvo_tipo, alvo_id): (String, String, String) = tx
        .query_row(
            "SELECT documento_id, alvo_tipo, alvo_id FROM documento_ligacao WHERE id = ?1",
            [ligacao_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    let d = carregar_visivel(tx, &documento_id, vis)?;
    tx.execute("DELETE FROM documento_ligacao WHERE id = ?1", [ligacao_id])?;
    let cat = nome_da_categoria(tx, &d.categoria_id)?;
    auditar(
        tx,
        "exclusao_logica",
        "documento",
        &documento_id,
        usuario_id,
        Some(resumo(
            &d,
            &cat,
            json!({ "ligacao": { "id": ligacao_id, "alvo_tipo": alvo_tipo, "alvo_id": alvo_id },
            "resumo": format!("{} ({cat}) desligado de {alvo_tipo}", d.titulo) }),
        )),
        None,
    )?;
    Ok(())
}

/// Arquivo de uma versão (a última quando `n` é nulo). Classe diferente de `geral` grava o
/// acesso em `acesso_sensivel`, na mesma transação.
pub fn abrir_arquivo(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
    n: Option<i64>,
    baixar: bool,
) -> Result<ArquivoDocumento, Erro> {
    let d = carregar_visivel(tx, id, vis)?;
    let (n, sha256, mime, nome): (i64, String, String, Option<String>) = tx
        .query_row(
            "SELECT v.n, v.blob_sha256, b.mime, v.nome_original FROM documento_versao v JOIN blob b ON b.sha256 = v.blob_sha256
             WHERE v.documento_id = ?1 AND (?2 IS NULL OR v.n = ?2) ORDER BY v.n DESC LIMIT 1",
            params![id, n],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    registrar_acesso(tx, usuario_id, &d, json!({ "documento_id": id, "versao": n }), baixar)?;
    let nome = nome.unwrap_or_else(|| format!("{}.{}", d.titulo, extensao(&mime)));
    Ok(ArquivoDocumento { sha256, mime, nome })
}

/// Classe diferente de `geral`: grava o acesso em `acesso_sensivel`, na mesma transação.
fn registrar_acesso(
    tx: &Transaction<'_>,
    usuario_id: &str,
    d: &DocumentoBd,
    mut alvo: Value,
    baixar: bool,
) -> Result<(), Erro> {
    if d.classe == ClasseSensibilidade::Geral {
        return Ok(());
    }
    if let Some(o) = alvo.as_object_mut() {
        o.insert("pessoa_id".into(), json!(d.pessoa_id));
        o.insert("acao".into(), json!(if baixar { "baixar" } else { "abrir" }));
    }
    tx.execute(
        "INSERT INTO acesso_sensivel (ocorrido_em, usuario_id, classe, tipo, alvo) VALUES (?1, ?2, ?3, 'documento', ?4)",
        params![relogio::agora(), usuario_id, d.classe.como_str(), alvo.to_string()],
    )?;
    Ok(())
}

/// Foto original de uma página da versão mais nova, com o mesmo registro de acesso.
pub fn abrir_pagina(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    id: &str,
    pagina: i64,
    baixar: bool,
) -> Result<ArquivoDocumento, Erro> {
    let d = carregar_visivel(tx, id, vis)?;
    let (sha256, mime, nome): (String, String, Option<String>) = tx
        .query_row(
            "SELECT g.blob_sha256, b.mime, g.nome_original FROM documento_pagina g JOIN blob b ON b.sha256 = g.blob_sha256
             WHERE g.n = ?2
               AND g.versao_id = (SELECT id FROM documento_versao WHERE documento_id = ?1 ORDER BY n DESC LIMIT 1)",
            params![id, pagina],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or(Erro::NaoEncontrado)?;
    registrar_acesso(tx, usuario_id, &d, json!({ "documento_id": id, "pagina": pagina }), baixar)?;
    let nome = nome.unwrap_or_else(|| format!("{} - página {pagina}.{}", d.titulo, extensao(&mime)));
    Ok(ArquivoDocumento { sha256, mime, nome })
}

fn extensao(mime: &str) -> &'static str {
    match mime {
        "application/pdf" => "pdf",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/heic" => "heic",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => "docx",
        _ => "bin",
    }
}

/// Documentos com validade vencida, para as pendências: em cada categoria, só o documento de
/// validade mais recente conta (um ASO novo resolve o vencido).
pub fn vencidos(
    conn: &Connection,
    pessoa_id: &str,
    vis: Visibilidade,
    hoje: Date,
) -> Result<Vec<(String, String, String)>, Erro> {
    // A Consulta não lista documentos (D13), nem como pendência.
    if !vis.documentos {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare_cached(
        "SELECT d.id, d.titulo, d.valido_ate, d.classe_sensibilidade FROM documento d
         WHERE d.pessoa_id = ?1 AND d.estado = 'ativo' AND d.valido_ate IS NOT NULL
           AND d.valido_ate = (SELECT max(x.valido_ate) FROM documento x
                               WHERE x.pessoa_id = d.pessoa_id AND x.categoria_id = d.categoria_id AND x.estado = 'ativo')
           AND d.valido_ate < ?2
         ORDER BY d.valido_ate",
    )?;
    let brutos: Vec<(String, String, String, String)> = stmt
        .query_map(params![pessoa_id, formatar_data(hoje)], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut saida = Vec::new();
    for (id, titulo, valido_ate, classe) in brutos {
        if vis.ve(classe_bd(&classe)?) {
            saida.push((id, titulo, valido_ate));
        }
    }
    Ok(saida)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn classe_nao_rebaixa_para_geral() {
        use ClasseSensibilidade as C;
        assert_eq!(classe_final(C::Saude, None).unwrap(), C::Saude);
        assert_eq!(classe_final(C::Pessoal, Some(C::Saude)).unwrap(), C::Saude);
        assert!(classe_final(C::Saude, Some(C::Geral)).is_err());
        assert_eq!(classe_final(C::Geral, Some(C::Geral)).unwrap(), C::Geral);
    }

    #[test]
    fn heic_entra_sem_pdf_derivado() {
        assert!(MIMES_DOCUMENTO.contains(&"image/heic"));
        assert!(!MIMES_PAGINA_DECODIFICAVEL.contains(&"image/heic"));
    }

    #[test]
    fn selo_so_protege_o_que_o_backup_externo_cobriu() {
        let criado = "2026-12-08T14:00:00.000Z";
        assert!(!selo(None, criado).protegido);
        assert_eq!(selo(None, criado).texto, "Salvo, ainda não protegido");
        assert!(!selo(Some("2026-12-08T13:59:59.999Z"), criado).protegido);
        let s = selo(Some("2026-12-08T15:30:00.000Z"), criado);
        assert!(s.protegido);
        assert_eq!(s.texto, "Protegido às 12:30", "hora local, UTC−3");
    }
}
