//! Gerador de dados sintéticos para desenvolvimento, previews e e2e (ADR 0016).
//!
//! Tudo é **claramente fictício**: os sobrenomes são "Exemplo", "de Teste", "Protótipo"…, a
//! instituição se chama "Instituição Fictícia de Exemplo" e não há CPF, telefone nem endereço.
//! Só roda num banco **sem usuários**: um banco de produção nunca é tocado.

use std::time::Duration;

use rusqlite::Transaction;
use zeris_dominio::Papel;

use crate::auth::{self, Autor, NovoUsuario};
use crate::contas::{self, LinkGerado};
use crate::erro::Erro;
use crate::preferencias;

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
}

impl Default for Opcoes {
    fn default() -> Self {
        Self {
            semente: 2026,
            usuarios_extras: 6,
            senha: SENHA_PADRAO.into(),
            duracao_sessao: Duration::from_secs(90 * 24 * 3600),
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

    Ok(Resumo {
        usuarios: criados,
        convites_pendentes,
        redefinicao: ("consulta".into(), redefinicao),
        convites_expirados: 1,
        convites_revogados: 1,
    })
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
