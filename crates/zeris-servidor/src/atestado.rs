//! Atestado em uma requisição (F1, fatia 3): ocorrência "Atestado" no vínculo ativo da pessoa,
//! documento na categoria "Atestado" e a ligação entre os dois, numa transação.
//!
//! Nada é calculado com o atestado nesta fatia: VA, VT e folha ficam para a F3 (D30). A
//! resposta só diz quantos plantões (ou dias de expediente) caem no período, pela escala.

use serde::{Deserialize, Serialize};
use serde_json::json;
use zeris_dominio::formatar_data;

use crate::blobs::BlobGravado;
use crate::documentos::{
    self, AlvoLigacao, CATEGORIA_ATESTADO, Gravacao, NovaLigacao, NovoArquivo, OrigemDocumento, RefDuplicata,
};
use crate::erro::Erro;
use crate::escala::{self, DiaDeTrabalho};
use crate::ficha::auditar;
use crate::ocorrencias::{self, DadosOcorrencia};
use crate::pessoas::{Visibilidade, data_opcional, opcional};
use crate::triagem::{TIPO_ATESTADO, data_br, sem_vinculo, vinculo_na_data};
use rusqlite::Transaction;

#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct NovoAtestado {
    pub pessoa_id: String,
    /// Primeiro dia (`YYYY-MM-DD`).
    pub inicio: String,
    /// Último dia, inclusive. Ausente = um dia só.
    #[serde(default)]
    pub fim: Option<String>,
    /// Fotos ou PDF, já enviados por `POST /arquivos`, em ordem (várias fotos = um documento).
    pub arquivos: Vec<NovoArquivo>,
    #[serde(default)]
    pub observacao: Option<String>,
    /// Ausente = `upload`.
    #[serde(default)]
    pub origem: Option<OrigemDocumento>,
}

/// Dias de trabalho da pessoa dentro do período, pela escala vigente.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct Afeta {
    /// "Afeta N plantões": plantões que começam no período mais dias de expediente.
    pub n: i64,
    pub dias: Vec<DiaDeTrabalho>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AtestadoCriado {
    pub ocorrencia_id: String,
    pub documento_id: String,
    pub afeta: Afeta,
    /// Documentos que já têm algum destes arquivos.
    pub duplicata_de: Vec<RefDuplicata>,
}

pub fn criar(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vis: Visibilidade,
    n: &NovoAtestado,
    derivado: Option<&BlobGravado>,
) -> Result<AtestadoCriado, Erro> {
    documentos::existe_pessoa(tx, &n.pessoa_id).map_err(|_| Erro::Invalido("pessoa inexistente".into()))?;
    let inicio = data_opcional(Some(&n.inicio), "início")?
        .ok_or_else(|| Erro::Invalido("informe o primeiro dia do atestado".into()))?;
    let fim = data_opcional(n.fim.as_deref(), "fim")?.unwrap_or(inicio);
    if fim < inicio {
        return Err(Erro::Invalido("o fim não pode ser antes do início".into()));
    }
    if n.arquivos.is_empty() {
        return Err(Erro::Invalido("envie a foto ou o PDF do atestado".into()));
    }
    let vinculo = vinculo_na_data(tx, &n.pessoa_id, &formatar_data(inicio))?
        .ok_or_else(|| sem_vinculo(tx, &n.pessoa_id, inicio))?;
    let observacao = opcional(n.observacao.as_deref(), 500, "observação")?;

    let dados = DadosOcorrencia {
        tipo_id: TIPO_ATESTADO.into(),
        inicio: formatar_data(inicio),
        fim: Some(formatar_data(fim)),
        observacao: observacao.clone(),
        ferias: None,
        versao: None,
    };
    let ocorrencia = ocorrencias::criar(tx, usuario_id, vis, &vinculo, &dados)?.id;

    let cat = documentos::categoria(tx, CATEGORIA_ATESTADO)?;
    if !cat.ativa {
        return Err(Erro::Invalido("a categoria Atestado está inativa: reative-a em Ajustes".into()));
    }
    if !vis.ve(cat.classe_sensibilidade) {
        return Err(Erro::Proibido);
    }
    let titulo = if fim == inicio {
        format!("Atestado de {}", data_br(inicio))
    } else {
        format!("Atestado de {} a {}", data_br(inicio), data_br(fim))
    };
    let g = Gravacao {
        pessoa_id: Some(&n.pessoa_id),
        categoria_id: CATEGORIA_ATESTADO,
        classe: cat.classe_sensibilidade,
        titulo: &titulo,
        data_referencia: Some(&dados.inicio),
        valido_ate: None,
        observacao: observacao.as_deref(),
        a_classificar: false,
        origem: n.origem.unwrap_or(OrigemDocumento::Upload),
        caminho_origem: None,
        data_sugerida: None,
    };
    let documento = documentos::gravar(tx, usuario_id, &g, &n.arquivos, derivado)?;
    let ligacao = NovaLigacao { alvo_tipo: AlvoLigacao::Ocorrencia, alvo_id: ocorrencia.clone() };
    documentos::inserir_ligacao(tx, &documento, &ligacao)?;
    let d = documentos::carregar(tx, &documento)?;
    let extra = json!({ "acao": "atestado", "paginas": n.arquivos.len(), "ligacoes": [ligacao] });
    auditar(
        tx,
        "criacao",
        "documento",
        &documento,
        usuario_id,
        None,
        Some(documentos::resumo(&d, &cat.nome, extra)),
    )?;

    let dias = escala::dias_do_vinculo(tx, &vinculo, inicio, fim)?;
    let shas: Vec<String> = n.arquivos.iter().map(|a| a.sha256.clone()).collect();
    Ok(AtestadoCriado {
        ocorrencia_id: ocorrencia,
        duplicata_de: documentos::duplicatas(tx, Some(&documento), &shas)?,
        documento_id: documento,
        afeta: Afeta { n: i64::try_from(dias.len()).unwrap_or(i64::MAX), dias },
    })
}
