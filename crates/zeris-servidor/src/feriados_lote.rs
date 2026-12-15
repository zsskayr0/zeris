//! Comandos de feriados em massa (D50), sem a interface, auditados com `origem = cli`:
//!
//! - `zeris feriados gerar <ano> --usuario X [--simular]`: cria os feriados nacionais **fixos**
//!   do ano (cada um com a lei) e, como `facultativo`, as datas móveis pela Páscoa (Carnaval,
//!   Quarta-feira de Cinzas e Corpus Christi). Não duplica e pode rodar de novo.
//! - `zeris feriados importar arquivo.csv --usuario X [--simular]`: `data;nome;tipo;abrangencia;
//!   uf;municipio_ibge;fonte`, para os estaduais e municipais pesquisados à mão. Tudo ou nada.
//!
//! A Sexta-feira Santa **não** é gerada: não é feriado nem facultativo federal; é feriado religioso
//! definido pelo município (Lei nº 9.093/1995, art. 2º), então entra pela importação.

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use time::{Date, Duration, Month};
use zeris_dominio::ficha::{AbrangenciaFeriado, TipoFeriado};
use zeris_dominio::{formatar_data, ler_data};

use crate::auditoria::{ComOrigem, EmLote};
use crate::erro::Erro;
use crate::escala::{self, AlteracaoFeriado, DadosFeriado};
use crate::importacao_cargos::{autor_direcao, campos, conferir_versao};
use crate::relogio;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Acao {
    Criar,
    /// Já existe na data com o mesmo nome, mas algum campo mudaria.
    Atualizar,
    SemMudanca,
    Erro(String),
}

#[derive(Debug, Clone)]
pub struct Linha {
    /// Linha do arquivo (o cabeçalho é a 1); 0 no gerador.
    pub numero: usize,
    pub data: String,
    pub nome: String,
    pub tipo: TipoFeriado,
    pub acao: Acao,
}

#[derive(Debug, Clone)]
pub struct Relatorio {
    pub linhas: Vec<Linha>,
    pub aplicado: bool,
    pub lote_id: String,
}

impl Relatorio {
    pub fn erros(&self) -> usize {
        self.linhas.iter().filter(|l| matches!(l.acao, Acao::Erro(_))).count()
    }
}

/// Domingo de Páscoa (calendário gregoriano; algoritmo anônimo de Meeus/Jones/Butcher).
pub fn pascoa(ano: i32) -> Option<Date> {
    let a = ano % 19;
    let (b, c) = (ano / 100, ano % 100);
    let (d, e) = (b / 4, b % 4);
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let (i, k) = (c / 4, c % 4);
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let mes = (h + l - 7 * m + 114) / 31;
    let dia = (h + l - 7 * m + 114) % 31 + 1;
    Date::from_calendar_date(ano, Month::try_from(u8::try_from(mes).ok()?).ok()?, u8::try_from(dia).ok()?)
        .ok()
}

const FONTE_MOVEL: &str = "Data móvel pela Páscoa; ponto facultativo federal fixado por portaria a cada ano \
                           (conferir a portaria do ano)";

/// O que o gerador cria para o ano: fixos nacionais (`feriado`, com a lei) e móveis
/// (`facultativo`). Sexta-feira Santa fica de fora (ver o aviso do módulo).
pub fn previsto(conn: &Connection, ano: i32) -> Result<Vec<DadosFeriado>, Erro> {
    let mut saida: Vec<DadosFeriado> = escala::sugestoes(conn, ano)?
        .into_iter()
        .map(|s| DadosFeriado {
            data: s.data,
            nome: s.nome,
            abrangencia: AbrangenciaFeriado::Nacional,
            tipo: TipoFeriado::Feriado,
            uf: None,
            municipio_ibge: None,
            fonte: Some(s.fonte),
        })
        .collect();
    let pascoa = pascoa(ano).ok_or_else(|| Erro::Invalido("ano fora da faixa".into()))?;
    for (dias, nome) in [
        (-48, "Carnaval (segunda-feira)"),
        (-47, "Carnaval (terça-feira)"),
        (-46, "Quarta-feira de Cinzas (até as 14h)"),
        (60, "Corpus Christi"),
    ] {
        saida.push(DadosFeriado {
            data: formatar_data(pascoa + Duration::days(dias)),
            nome: nome.to_string(),
            abrangencia: AbrangenciaFeriado::Nacional,
            tipo: TipoFeriado::Facultativo,
            uf: None,
            municipio_ibge: None,
            fonte: Some(FONTE_MOVEL.to_string()),
        });
    }
    saida.sort_by(|a, b| (&a.data, &a.nome).cmp(&(&b.data, &b.nome)));
    Ok(saida)
}

/// Gera (ou simula) os nacionais do ano em nome de `login` (Direção ativa).
pub fn gerar(conn: &mut Connection, ano: i32, login: &str, simular: bool) -> Result<Relatorio, Erro> {
    conferir_versao(conn)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let autor = autor_direcao(&tx, login)?;
    let previstos = previsto(&tx, ano)?;
    let lote_id = relogio::novo_id();
    let linhas = {
        let _origem = ComOrigem::iniciar("cli");
        let _lote = EmLote::iniciar(&lote_id);
        let mut linhas = Vec::new();
        for d in previstos {
            // Sem duplicar: o mesmo nome na data, ou outro registro nacional na data (a Direção
            // pode ter cadastrado "Natal" com outra grafia) e do mesmo tipo.
            let existe: bool = tx
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM feriado WHERE data = ?1 AND
                        (nome = ?2 OR (abrangencia = 'nacional' AND tipo = ?3)))",
                    rusqlite::params![d.data, d.nome, d.tipo.codigo()],
                    |r| r.get(0),
                )
                .map_err(Erro::from)?;
            let (data, nome, tipo) = (d.data.clone(), d.nome.clone(), d.tipo);
            let acao = if existe {
                Acao::SemMudanca
            } else {
                escala::inserir_feriado(&tx, &autor, d)?;
                Acao::Criar
            };
            linhas.push(Linha { numero: 0, data, nome, tipo, acao });
        }
        linhas
    };
    fechar(tx, linhas, lote_id, simular)
}

fn fechar(
    tx: Transaction<'_>,
    linhas: Vec<Linha>,
    lote_id: String,
    simular: bool,
) -> Result<Relatorio, Erro> {
    let erros = linhas.iter().any(|l| matches!(l.acao, Acao::Erro(_)));
    let aplicado = !simular && !erros;
    if aplicado {
        tx.commit()?;
    }
    Ok(Relatorio { linhas, aplicado, lote_id })
}

struct Registro {
    numero: usize,
    data: String,
    nome: String,
    tipo: String,
    abrangencia: String,
    uf: String,
    municipio_ibge: String,
    fonte: String,
}

const COLUNAS: [&str; 7] = ["data", "nome", "tipo", "abrangencia", "uf", "municipio_ibge", "fonte"];

fn ler_csv(texto: &str) -> Result<Vec<Registro>, Erro> {
    let texto = texto.trim_start_matches('\u{feff}');
    let mut linhas = texto.lines().enumerate().filter(|(_, l)| !l.trim().is_empty());
    let (_, cabecalho) = linhas.next().ok_or_else(|| Erro::Invalido("arquivo vazio".into()))?;
    let sep = if cabecalho.contains(';') { ';' } else { ',' };
    let colunas: Vec<String> = campos(cabecalho, sep).iter().map(|c| c.trim().to_lowercase()).collect();
    if let Some(c) = colunas.iter().find(|c| !COLUNAS.contains(&c.as_str())) {
        return Err(Erro::Invalido(format!("coluna desconhecida: {c} (aceitas: {})", COLUNAS.join(", "))));
    }
    let pos = |nome: &str| colunas.iter().position(|c| c == nome);
    let (Some(i_data), Some(i_nome), Some(i_abr)) = (pos("data"), pos("nome"), pos("abrangencia")) else {
        return Err(Erro::Invalido("o cabeçalho precisa das colunas data, nome e abrangencia".into()));
    };
    let (i_tipo, i_uf, i_mun, i_fonte) = (pos("tipo"), pos("uf"), pos("municipio_ibge"), pos("fonte"));
    let mut saida = Vec::new();
    for (n, l) in linhas {
        let c = campos(l, sep);
        let pega =
            |i: Option<usize>| i.and_then(|i| c.get(i)).map(|v| v.trim().to_string()).unwrap_or_default();
        saida.push(Registro {
            numero: n + 1,
            data: pega(Some(i_data)),
            nome: pega(Some(i_nome)),
            tipo: pega(i_tipo),
            abrangencia: pega(Some(i_abr)),
            uf: pega(i_uf),
            municipio_ibge: pega(i_mun),
            fonte: pega(i_fonte),
        });
    }
    if saida.len() > 2000 {
        return Err(Erro::Invalido("no máximo 2000 linhas por arquivo".into()));
    }
    Ok(saida)
}

fn data(s: &str) -> Result<String, Erro> {
    let s = s.trim();
    let iso = match s.split('/').collect::<Vec<_>>().as_slice() {
        [d, m, a] if a.len() == 4 => format!("{a}-{m:0>2}-{d:0>2}"),
        _ => s.to_string(),
    };
    ler_data(&iso)
        .map(formatar_data)
        .map_err(|_| Erro::Invalido(format!("data inválida: {s:?} (use AAAA-MM-DD ou dd/mm/aaaa)")))
}

fn dados(r: &Registro) -> Result<DadosFeriado, Erro> {
    let tipo = match r.tipo.trim().to_lowercase().as_str() {
        "" => TipoFeriado::Feriado,
        t => TipoFeriado::de_codigo(t).ok_or_else(|| {
            Erro::Invalido(format!("tipo desconhecido: {t:?} (use feriado ou facultativo)"))
        })?,
    };
    let abrangencia = AbrangenciaFeriado::de_codigo(r.abrangencia.trim().to_lowercase().as_str())
        .ok_or_else(|| {
            Erro::Invalido(format!(
                "abrangência desconhecida: {:?} (use nacional, estadual ou municipal)",
                r.abrangencia
            ))
        })?;
    let vazio = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_string());
    Ok(DadosFeriado {
        data: data(&r.data)?,
        nome: r.nome.clone(),
        abrangencia,
        tipo,
        uf: vazio(&r.uf),
        municipio_ibge: vazio(&r.municipio_ibge),
        fonte: vazio(&r.fonte),
    })
}

fn linha(tx: &Transaction<'_>, autor: &str, r: &Registro) -> Result<(Acao, TipoFeriado), Erro> {
    let pedido = dados(r)?;
    let tipo = pedido.tipo;
    let pedido = escala::validar_dados_feriado(tx, pedido)?;
    let existente: Option<(String, i64)> = tx
        .query_row(
            "SELECT id, versao FROM feriado WHERE data = ?1 AND nome = ?2",
            [&pedido.data, &pedido.nome],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    let Some((id, versao)) = existente else {
        escala::inserir_feriado(tx, autor, pedido)?;
        return Ok((Acao::Criar, tipo));
    };
    let atual = escala::feriado(tx, &id)?;
    if (atual.abrangencia, atual.tipo, &atual.uf, &atual.municipio_ibge, &atual.fonte)
        == (pedido.abrangencia, pedido.tipo, &pedido.uf, &pedido.municipio_ibge, &pedido.fonte)
    {
        return Ok((Acao::SemMudanca, tipo));
    }
    let vazio_ou = |v: &Option<String>| Some(v.clone().unwrap_or_default());
    escala::alterar_feriado(
        tx,
        autor,
        &id,
        &AlteracaoFeriado {
            data: None,
            nome: None,
            abrangencia: Some(pedido.abrangencia),
            tipo: Some(pedido.tipo),
            uf: vazio_ou(&pedido.uf),
            municipio_ibge: vazio_ou(&pedido.municipio_ibge),
            fonte: vazio_ou(&pedido.fonte),
            versao,
        },
    )?;
    Ok((Acao::Atualizar, tipo))
}

/// Importa (ou simula) o CSV em nome de `login` (Direção ativa). Uma linha com erro e nada é gravado.
pub fn importar(conn: &mut Connection, texto: &str, login: &str, simular: bool) -> Result<Relatorio, Erro> {
    conferir_versao(conn)?;
    let registros = ler_csv(texto)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let autor = autor_direcao(&tx, login)?;
    let lote_id = relogio::novo_id();
    let linhas = {
        let _origem = ComOrigem::iniciar("cli");
        let _lote = EmLote::iniciar(&lote_id);
        let mut vistos = std::collections::HashSet::new();
        let mut linhas = Vec::new();
        for r in &registros {
            let chave = (data(&r.data).unwrap_or_else(|_| r.data.clone()), r.nome.trim().to_lowercase());
            let (acao, tipo) = if !vistos.insert(chave) {
                (Acao::Erro("feriado repetido no arquivo (mesma data e nome)".into()), TipoFeriado::Feriado)
            } else {
                tx.execute_batch("SAVEPOINT linha")?;
                match linha(&tx, &autor, r) {
                    Ok(x) => {
                        tx.execute_batch("RELEASE linha")?;
                        x
                    }
                    Err(e) => {
                        tx.execute_batch("ROLLBACK TO linha; RELEASE linha")?;
                        (Acao::Erro(e.mensagem_usuario()), TipoFeriado::Feriado)
                    }
                }
            };
            linhas.push(Linha {
                numero: r.numero,
                data: data(&r.data).unwrap_or_else(|_| r.data.clone()),
                nome: r.nome.trim().to_string(),
                tipo,
                acao,
            });
        }
        linhas
    };
    fechar(tx, linhas, lote_id, simular)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn pascoa_de_anos_conhecidos() {
        let dia = |a, m, d| Date::from_calendar_date(a, Month::try_from(m).unwrap(), d).unwrap();
        assert_eq!(pascoa(2024), Some(dia(2024, 3, 31)));
        assert_eq!(pascoa(2025), Some(dia(2025, 4, 20)));
        assert_eq!(pascoa(2026), Some(dia(2026, 4, 5)));
        assert_eq!(pascoa(2027), Some(dia(2027, 3, 28)));
        assert_eq!(pascoa(2038), Some(dia(2038, 4, 25)));
    }

    #[test]
    fn csv_aceita_ponto_e_virgula_e_colunas_opcionais() {
        let r = ler_csv("data;nome;abrangencia\n01/02/2027;Aniversário;municipal\n").unwrap();
        assert_eq!((r[0].numero, r[0].data.as_str(), r[0].tipo.as_str()), (2, "01/02/2027", ""));
        assert!(ler_csv("data;nome\n2027-01-01;X\n").is_err());
        assert!(ler_csv("data;nome;abrangencia;extra\n").is_err());
    }
}
