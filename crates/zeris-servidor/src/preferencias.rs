//! Preferências de interface por perfil (D26; especificação F0-interface-v2 §2).
//!
//! Ficam no servidor para valer em todos os aparelhos. Vale a última escrita (`versao` sobe a
//! cada gravação). Não são auditadas: preferência visual não é dado de RH.

use rusqlite::{Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::erro::Erro;
use crate::relogio;

/// Matiz de destaque padrão (D25: 184°).
pub const MATIZ_PADRAO: u16 = 184;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Tema {
    #[default]
    Escuro,
    Claro,
    /// Segue o tema do aparelho.
    Sistema,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum TamanhoTexto {
    Pequeno,
    #[default]
    Normal,
    Grande,
    Maior,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Densidade {
    #[default]
    Confortavel,
    Compacta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Transparencia {
    #[default]
    Completa,
    /// Superfícies sólidas no lugar do desfoque.
    Reduzida,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Movimento {
    /// Segue "reduzir movimento" do aparelho.
    #[default]
    Sistema,
    Completo,
    Reduzido,
}

/// Preferências completas de um perfil. Sem nada salvo, valem os padrões.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(default)]
pub struct Preferencias {
    pub tema: Tema,
    /// Matiz da cor de destaque, 0–359.
    #[schema(minimum = 0, maximum = 359)]
    pub destaque_matiz: u16,
    /// Id da fonte (`[a-z0-9-]{1,40}`). O servidor não conhece o portfólio: a interface volta ao
    /// padrão se o id não existir.
    pub fonte: String,
    pub tamanho_texto: TamanhoTexto,
    pub densidade: Densidade,
    pub menu_recolhido: bool,
    pub transparencia: Transparencia,
    pub movimento: Movimento,
    /// Matiz do avatar, 0–359; `null` = derivado do login.
    #[schema(minimum = 0, maximum = 359)]
    pub avatar_matiz: Option<u16>,
    /// Id do símbolo no lugar das iniciais (`[a-z0-9-]{1,40}`); `null` = iniciais.
    pub avatar_simbolo: Option<String>,
    /// Tela de Documentos: um clique simples num arquivo abre o painel lateral.
    pub documentos_painel: bool,
}

impl Default for Preferencias {
    fn default() -> Self {
        Self {
            tema: Tema::default(),
            destaque_matiz: MATIZ_PADRAO,
            fonte: "padrao".into(),
            tamanho_texto: TamanhoTexto::default(),
            densidade: Densidade::default(),
            menu_recolhido: false,
            transparencia: Transparencia::default(),
            movimento: Movimento::default(),
            avatar_matiz: None,
            avatar_simbolo: None,
            documentos_painel: true,
        }
    }
}

/// Corpo do `PATCH`: só os campos que mudam; campo ausente = sem mudança. Só os campos do avatar
/// aceitam `null`. Campo desconhecido ou valor fora do domínio = 422, e nada é gravado.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct PreferenciasParciais {
    #[schema(nullable = false)]
    pub tema: Option<Tema>,
    #[schema(minimum = 0, maximum = 359, nullable = false)]
    pub destaque_matiz: Option<u16>,
    #[schema(nullable = false)]
    pub fonte: Option<String>,
    #[schema(nullable = false)]
    pub tamanho_texto: Option<TamanhoTexto>,
    #[schema(nullable = false)]
    pub densidade: Option<Densidade>,
    #[schema(nullable = false)]
    pub menu_recolhido: Option<bool>,
    #[schema(nullable = false)]
    pub transparencia: Option<Transparencia>,
    #[schema(nullable = false)]
    pub movimento: Option<Movimento>,
    /// `null` volta ao matiz derivado do login.
    #[schema(minimum = 0, maximum = 359, nullable)]
    pub avatar_matiz: Option<u16>,
    /// `null` volta às iniciais.
    #[schema(nullable)]
    pub avatar_simbolo: Option<String>,
    #[schema(nullable = false)]
    pub documentos_painel: Option<bool>,
}

fn invalido(campo: &str, regra: &str) -> Erro {
    Erro::Invalido(format!("preferência {campo:?} inválida: {regra}"))
}

fn opcao<T: serde::de::DeserializeOwned>(campo: &str, v: &Value, opcoes: &str) -> Result<T, Erro> {
    serde_json::from_value(v.clone()).map_err(|_| invalido(campo, &format!("use {opcoes}")))
}

fn matiz(campo: &str, v: &Value) -> Result<u16, Erro> {
    v.as_u64()
        .filter(|m| *m <= 359)
        .and_then(|m| u16::try_from(m).ok())
        .ok_or_else(|| invalido(campo, "use um número inteiro de 0 a 359"))
}

fn identificador(campo: &str, v: &Value) -> Result<String, Erro> {
    let ok = |s: &str| {
        (1..=40).contains(&s.len())
            && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    };
    v.as_str()
        .filter(|s| ok(s))
        .map(str::to_string)
        .ok_or_else(|| invalido(campo, "use de 1 a 40 caracteres entre a-z, 0-9 e hífen"))
}

/// Aplica um corpo parcial sobre `p`. Campo ausente = sem mudança; campo desconhecido ou valor
/// fora do domínio = 422, e nada muda.
pub fn aplicar(p: &Preferencias, parcial: &Value) -> Result<Preferencias, Erro> {
    let Some(campos) = parcial.as_object() else {
        return Err(Erro::Invalido("as preferências precisam vir num objeto JSON".into()));
    };
    let mut novo = p.clone();
    for (campo, v) in campos {
        let c = campo.as_str();
        match c {
            "tema" => novo.tema = opcao(c, v, "escuro, claro ou sistema")?,
            "destaque_matiz" => novo.destaque_matiz = matiz(c, v)?,
            "fonte" => novo.fonte = identificador(c, v)?,
            "tamanho_texto" => novo.tamanho_texto = opcao(c, v, "pequeno, normal, grande ou maior")?,
            "densidade" => novo.densidade = opcao(c, v, "confortavel ou compacta")?,
            "menu_recolhido" => {
                novo.menu_recolhido = v.as_bool().ok_or_else(|| invalido(c, "use true ou false"))?;
            }
            "transparencia" => novo.transparencia = opcao(c, v, "completa ou reduzida")?,
            "movimento" => novo.movimento = opcao(c, v, "sistema, completo ou reduzido")?,
            "avatar_matiz" => novo.avatar_matiz = if v.is_null() { None } else { Some(matiz(c, v)?) },
            "avatar_simbolo" => {
                novo.avatar_simbolo = if v.is_null() { None } else { Some(identificador(c, v)?) };
            }
            "documentos_painel" => {
                novo.documentos_painel = v.as_bool().ok_or_else(|| invalido(c, "use true ou false"))?;
            }
            _ => return Err(Erro::Invalido(format!("preferência desconhecida: {campo:?}"))),
        }
    }
    Ok(novo)
}

/// Preferências do usuário, ou os padrões se nada foi salvo. Um campo gravado que deixou de
/// ser válido (versão antiga) volta ao padrão em vez de quebrar a sessão.
pub fn ler(conn: &Connection, usuario_id: &str) -> Result<Preferencias, Erro> {
    let dados: Option<String> = conn
        .query_row("SELECT dados FROM preferencia_usuario WHERE usuario_id = ?1", [usuario_id], |r| r.get(0))
        .optional()?;
    let Some(dados) = dados else {
        return Ok(Preferencias::default());
    };
    let salvo: Map<String, Value> = serde_json::from_str(&dados).unwrap_or_default();
    let mut p = Preferencias::default();
    for (campo, v) in salvo {
        let um = Value::Object(Map::from_iter([(campo.clone(), v)]));
        match aplicar(&p, &um) {
            Ok(novo) => p = novo,
            Err(_) => tracing::warn!(%campo, "preferência gravada inválida; usando o padrão"),
        }
    }
    Ok(p)
}

/// Aplica o corpo parcial e grava o objeto completo. Devolve as preferências resultantes.
pub fn atualizar(tx: &Transaction<'_>, usuario_id: &str, parcial: &Value) -> Result<Preferencias, Erro> {
    let novo = aplicar(&ler(tx, usuario_id)?, parcial)?;
    let dados = serde_json::to_string(&novo).map_err(|e| Erro::interno(format!("preferências: {e}")))?;
    tx.execute(
        "INSERT INTO preferencia_usuario (usuario_id, dados, versao, atualizado_em) VALUES (?1, ?2, 1, ?3)
         ON CONFLICT (usuario_id) DO UPDATE
            SET dados = excluded.dados, versao = versao + 1, atualizado_em = excluded.atualizado_em",
        rusqlite::params![usuario_id, dados, relogio::agora()],
    )?;
    Ok(novo)
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    #[test]
    fn padroes_da_especificacao() {
        let p = serde_json::to_value(Preferencias::default()).unwrap();
        assert_eq!(
            p,
            json!({
                "tema": "escuro", "destaque_matiz": 184, "fonte": "padrao", "tamanho_texto": "normal",
                "densidade": "confortavel", "menu_recolhido": false, "transparencia": "completa",
                "movimento": "sistema", "avatar_matiz": null, "avatar_simbolo": null,
                "documentos_painel": true
            })
        );
    }

    #[test]
    fn parcial_muda_so_o_que_veio_e_null_limpa_o_avatar() {
        let base =
            aplicar(&Preferencias::default(), &json!({ "avatar_matiz": 10, "avatar_simbolo": "folha" }))
                .unwrap();
        let p = aplicar(&base, &json!({ "tema": "claro", "avatar_matiz": null })).unwrap();
        assert_eq!(p.tema, Tema::Claro);
        assert_eq!(p.avatar_matiz, None);
        assert_eq!(p.avatar_simbolo.as_deref(), Some("folha"));
        assert_eq!(p.destaque_matiz, MATIZ_PADRAO);
    }

    #[test]
    fn documentos_painel_liga_e_desliga() {
        let p = aplicar(&Preferencias::default(), &json!({ "documentos_painel": false })).unwrap();
        assert!(!p.documentos_painel);
        assert!(aplicar(&p, &json!({ "tema": "claro" })).map(|q| !q.documentos_painel).unwrap());
        assert!(aplicar(&p, &json!({ "documentos_painel": true })).unwrap().documentos_painel);
        for ruim in [json!({ "documentos_painel": "nao" }), json!({ "documentos_painel": null })] {
            assert!(aplicar(&p, &ruim).is_err(), "{ruim}");
        }
    }

    #[test]
    fn fora_do_dominio_e_recusado() {
        let base = Preferencias::default();
        for corpo in [
            json!({ "tema": "rosa" }),
            json!({ "destaque_matiz": 360 }),
            json!({ "destaque_matiz": -1 }),
            json!({ "destaque_matiz": 12.5 }),
            json!({ "fonte": "Inter" }),
            json!({ "fonte": "" }),
            json!({ "fonte": "a".repeat(41) }),
            json!({ "menu_recolhido": "sim" }),
            json!({ "avatar_simbolo": "com espaço" }),
            json!({ "cor_do_fundo": "azul" }),
            json!(["tema"]),
        ] {
            assert!(aplicar(&base, &corpo).is_err(), "{corpo}");
        }
        assert!(aplicar(&base, &json!({ "destaque_matiz": 0, "fonte": "a".repeat(40) })).is_ok());
    }
}
