//! Gerador de dados sintéticos para desenvolvimento, previews e e2e (ADR 0016).
//!
//! Tudo é **claramente fictício**: os sobrenomes são "Exemplo", "de Teste", "Protótipo"…, a
//! instituição se chama "Instituição Fictícia de Exemplo", os telefones usam o DDD inexistente
//! `00`, os e-mails o domínio reservado `.invalid` e os valores de salário são redondos.
//! Os CPFs têm dígito verificador válido (o servidor exige), mas são **sorteados na hora da
//! execução**: nenhum CPF fica escrito no código.
//! Só roda num banco **sem usuários**: um banco de produção nunca é tocado.

use std::collections::HashSet;
use std::time::Duration;

use rusqlite::Transaction;
use serde_json::json;
use time::{Date, Month};
use zeris_dominio::{Competencia, Cpf, Papel, TipoVinculo, formatar_data};

use crate::auth::{self, Autor, NovoUsuario};
use crate::cadastros;
use crate::contas::{self, LinkGerado};
use crate::erro::Erro;
use crate::pessoas::{
    self, AlteracaoCampo, CampoPessoa, ComoAlterar, Desligamento, NovaPessoa, NovoVinculo, Readmissao,
    TipoAlteracao, TipoEscala, ValorCampo, ValorVinculo,
};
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
}

impl Default for Opcoes {
    fn default() -> Self {
        Self {
            semente: 2026,
            usuarios_extras: 6,
            senha: SENHA_PADRAO.into(),
            duracao_sessao: Duration::from_secs(90 * 24 * 3600),
            pessoas: 30,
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
    let pessoas = popular_pessoas(tx, &direcao, &mut sorteio, o.pessoas, &cargos, &equipes)?;

    Ok(Resumo {
        usuarios: criados,
        convites_pendentes,
        redefinicao: ("consulta".into(), redefinicao),
        convites_expirados: 1,
        convites_revogados: 1,
        pessoas,
        cargos: cargos.len(),
        equipes: equipes.len(),
    })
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
fn popular_pessoas(
    tx: &Transaction<'_>,
    autor: &str,
    sorteio: &mut Sorteio,
    quantidade: usize,
    cargos: &[String],
    equipes: &[String],
) -> Result<usize, Erro> {
    let hoje = relogio::hoje();
    let proximo_mes = Competencia::da_data(hoje).proxima().primeiro_dia();
    let mut cpfs = HashSet::new();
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
        let admissao = sorteio.data(2019, 6);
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
                };
                pessoas::desligar(tx, autor, &vid, &fim, "sintetico")?;
                let mut novo = vinculo(
                    TipoVinculo::Clt,
                    Some(Date::from_calendar_date(2024, Month::March, 1).expect("data fixa")),
                );
                plantao(&mut novo, &cargos[1]);
                pessoas::readmitir(
                    tx,
                    autor,
                    &criado.id,
                    &Readmissao { vinculo: novo, encerrar_anterior: None },
                    "sintetico",
                )?;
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
                let fim = Desligamento { data: None, desconhecida: true, motivo: None };
                pessoas::desligar(tx, autor, &vid, &fim, "sintetico")?;
            }
            Roteiro::Desligada => {
                let ultimo = admissao + time::Duration::days(300 + sorteio.ate(500) as i64);
                let ultimo = ultimo.min(hoje - time::Duration::days(1));
                let fim = Desligamento {
                    data: Some(formatar_data(ultimo)),
                    desconhecida: false,
                    motivo: Some(MOTIVOS_DESLIGAMENTO[i % MOTIVOS_DESLIGAMENTO.len()].into()),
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
    }
    Ok(quantidade)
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
