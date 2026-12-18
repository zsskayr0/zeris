//! Vigência: intervalo meio-aberto `[inicio, fim)` com `fim` nulo = vigente (ADR 0005).
//!
//! Além do tipo [`Vigencia`], este módulo tem o **helper único** que todas as tabelas com
//! vigência usam (`vinculo_cargo`, `vinculo_escala`, `vinculo_salario_excecao`,
//! `cargo_salario`, `equipe_ancora`…). Ele trabalha só em memória: recebe as linhas atuais de
//! uma série (as linhas de um mesmo dono, ex.: o cargo de um vínculo), aplica uma
//! [`Alteracao`] e devolve um [`Plano`] com o resultado e os passos para gravar no banco.
//!
//! - **Mudança** (fato novo) em `D`: a linha vigente em `D` passa a terminar em `D` (último dia
//!   `D − 1`) e uma linha nova começa em `D`. Se a linha vigente já começa em `D`, não há o que
//!   fechar: é caso de correção. Uma data futura é uma **mudança agendada**.
//! - **Correção** (estava errado) em `D`: o valor passa a ser outro de `D` até o fim da linha
//!   vigente em `D`. Se a linha começa em `D`, o valor muda no lugar.
//! - **Mover início** de uma linha: move a fronteira com a linha anterior encostada.
//! - **Remover** uma linha: a linha anterior encostada se estende para cobrir o espaço
//!   (é assim que se cancela uma mudança agendada).
//!
//! Depois de qualquer operação, linhas encostadas com o mesmo valor viram uma só. É isso que
//! faz uma correção "mover a fronteira": se o cargo mudou em março mas o certo é fevereiro,
//! corrigir "a partir de fevereiro" com o cargo novo encosta e junta as duas linhas.

use time::Date;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ErroVigencia {
    #[error("o fim da vigência ({}) precisa ser depois do início ({})", br(*fim), br(*inicio))]
    FimAntesDoInicio { inicio: Date, fim: Date },
    #[error("vigências sobrepostas: uma começa em {} e outra em {}", br(a.inicio), br(b.inicio))]
    Sobreposicao { a: Vigencia, b: Vigencia },
    #[error("o valor em {} já é esse; nada a alterar", br(*data))]
    ValorIgual { data: Date },
    #[error(
        "já existe um valor começando em {}; para trocá-lo, use correção em vez de mudança",
        br(*data)
    )]
    MudancaNoInicio { data: Date },
    #[error("não há valor vigente em {} para encerrar", br(*data))]
    NadaVigente { data: Date },
    #[error("linha de vigência não encontrada")]
    LinhaInexistente,
    #[error("a nova data de início ({}) engoliria uma linha inteira", br(*data))]
    FronteiraInvalida { data: Date },
    #[error("ficaria sem valor {}", periodo(*de, *ate))]
    Buraco { de: Date, ate: Option<Date> },
    #[error("há valor fora do período permitido (a partir de {})", br(*data))]
    ForaDoPeriodo { data: Date },
    #[error("o período começa em {}; não pode haver valor a partir de {}", br(*inicio), br(*data))]
    AntesDoInicio { data: Date, inicio: Date },
    #[error("é preciso ter um valor desde {}", br(*inicio))]
    SemValor { inicio: Date },
}

/// Data no formato da interface (`dd/mm/aaaa`), para mensagens.
pub fn br(d: Date) -> String {
    format!("{:02}/{:02}/{:04}", d.day(), d.month() as u8, d.year())
}

fn periodo(de: Date, ate: Option<Date>) -> String {
    match ate.and_then(|a| a.previous_day()) {
        Some(ultimo) if ultimo == de => format!("em {}", br(de)),
        Some(ultimo) => format!("de {} a {}", br(de), br(ultimo)),
        None => format!("a partir de {}", br(de)),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Vigencia {
    pub inicio: Date,
    /// Exclusivo. `None` = ainda vigente.
    pub fim: Option<Date>,
}

impl Vigencia {
    pub fn nova(inicio: Date, fim: Option<Date>) -> Result<Self, ErroVigencia> {
        if let Some(f) = fim
            && f <= inicio
        {
            return Err(ErroVigencia::FimAntesDoInicio { inicio, fim: f });
        }
        Ok(Self { inicio, fim })
    }

    pub fn aberta(inicio: Date) -> Self {
        Self { inicio, fim: None }
    }

    pub fn contem(&self, d: Date) -> bool {
        d >= self.inicio && self.fim.is_none_or(|f| d < f)
    }

    pub fn sobrepoe(&self, outra: &Vigencia) -> bool {
        let a_comeca_antes_do_fim_de_b = outra.fim.is_none_or(|f| self.inicio < f);
        let b_comeca_antes_do_fim_de_a = self.fim.is_none_or(|f| outra.inicio < f);
        a_comeca_antes_do_fim_de_b && b_comeca_antes_do_fim_de_a
    }

    /// `true` se esta vigência cabe inteira dentro de `outra`.
    pub fn dentro_de(&self, outra: &Vigencia) -> bool {
        self.inicio >= outra.inicio
            && match (self.fim, outra.fim) {
                (_, None) => true,
                (None, Some(_)) => false,
                (Some(a), Some(b)) => a <= b,
            }
    }

    /// "Mudança": encerra esta vigência em `data` (exclusivo) e devolve a nova, aberta a partir dela.
    pub fn mudar_em(&self, data: Date) -> Result<(Vigencia, Vigencia), ErroVigencia> {
        let encerrada = Vigencia::nova(self.inicio, Some(data))?;
        let nova = Vigencia::nova(data, self.fim)?;
        Ok((encerrada, nova))
    }
}

/// Verifica que nenhuma vigência da lista se sobrepõe a outra.
pub fn validar_sem_sobreposicao(vigencias: &[Vigencia]) -> Result<(), ErroVigencia> {
    let mut ordenadas: Vec<Vigencia> = vigencias.to_vec();
    ordenadas.sort_by_key(|v| v.inicio);
    for par in ordenadas.windows(2) {
        if par[0].sobrepoe(&par[1]) {
            return Err(ErroVigencia::Sobreposicao { a: par[0], b: par[1] });
        }
    }
    Ok(())
}

/// Devolve o item vigente em `data`, se houver.
pub fn vigente_em<T>(itens: &[(Vigencia, T)], data: Date) -> Option<&T> {
    itens.iter().find(|(v, _)| v.contem(data)).map(|(_, t)| t)
}

// ---------------------------------------------------------------------------------------------
// Helper único de vigência
// ---------------------------------------------------------------------------------------------

/// Uma linha de uma série com vigência. `id` é `None` só nas linhas que o plano vai inserir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Linha<K, T> {
    pub id: Option<K>,
    pub vigencia: Vigencia,
    pub valor: T,
}

impl<K, T> Linha<K, T> {
    pub fn existente(id: K, vigencia: Vigencia, valor: T) -> Self {
        Self { id: Some(id), vigencia, valor }
    }
}

/// O que fazer com o espaço que a linha excluída deixa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lacuna {
    /// A linha anterior (que termina onde a excluída começa) se estende.
    Anterior,
    /// A linha seguinte (que começa onde a excluída termina) passa a começar mais cedo.
    Seguinte,
    /// Fica sem valor.
    Buraco,
}

/// O que se quer fazer numa série. `valor: None` significa "sem valor a partir de `data`"
/// (só faz sentido em séries que admitem intervalo vazio, como a exceção de salário).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Alteracao<K, T> {
    Mudanca {
        data: Date,
        valor: Option<T>,
    },
    Correcao {
        data: Date,
        valor: Option<T>,
    },
    MoverInicio {
        id: K,
        inicio: Date,
    },
    Remover {
        id: K,
    },
    /// Edita uma linha no lugar: nova vigência e, se `valor` vem, novo valor. Não mexe nas outras;
    /// se sobrepõe alguma, é erro.
    Editar {
        id: K,
        vigencia: Vigencia,
        valor: Option<T>,
    },
    /// Exclui uma linha, escolhendo o que fazer com o espaço.
    Excluir {
        id: K,
        lacuna: Lacuna,
    },
    /// A lista final de linhas. As com `id` mantêm a identidade; as sem, são novas; as que
    /// faltam, saem. Só o resultado é validado.
    Substituir {
        linhas: Vec<Linha<K, T>>,
    },
    /// "Pinta" `[inicio, fim)` com o valor (`fim` exclusivo; `None` = até hoje, sem fim). Corta
    /// as linhas que se sobrepõem; o que valia depois do fim continua valendo a partir dele.
    /// `valor: None` deixa o intervalo sem valor. É uma correção (fato antigo).
    Periodo {
        inicio: Date,
        fim: Option<Date>,
        valor: Option<T>,
    },
}

impl<K, T> Alteracao<K, T> {
    /// `true` para mudança (fato novo); `false` para as formas de correção.
    pub fn e_mudanca(&self) -> bool {
        matches!(self, Alteracao::Mudanca { .. })
    }
}

/// Passo para gravar no banco. Os passos vêm numa ordem que nunca sobrepõe linhas no meio do
/// caminho: remoções, depois encolhimentos, depois os demais ajustes, depois inserções.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Passo<K, T> {
    Remover { id: K },
    Ajustar { id: K, vigencia: Vigencia, valor: T },
    Inserir { vigencia: Vigencia, valor: T },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plano<K, T> {
    /// A série inteira depois da alteração, em ordem de início.
    pub resultado: Vec<Linha<K, T>>,
    pub passos: Vec<Passo<K, T>>,
}

fn ordenar<K: Clone, T: Clone>(linhas: &[Linha<K, T>]) -> Vec<Linha<K, T>> {
    let mut v = linhas.to_vec();
    v.sort_by_key(|l| l.vigencia.inicio);
    v
}

/// Junta linhas encostadas com o mesmo valor. A linha resultante fica com o id da primeira
/// que tiver id (a mais antiga), para preservar a identidade no banco.
fn normalizar<K: Clone, T: Clone + PartialEq>(linhas: Vec<Linha<K, T>>) -> Vec<Linha<K, T>> {
    let mut saida: Vec<Linha<K, T>> = Vec::with_capacity(linhas.len());
    for l in linhas {
        if let Some(ultima) = saida.last_mut()
            && ultima.vigencia.fim == Some(l.vigencia.inicio)
            && ultima.valor == l.valor
        {
            ultima.vigencia.fim = l.vigencia.fim;
            if ultima.id.is_none() {
                ultima.id = l.id;
            }
            continue;
        }
        saida.push(l);
    }
    saida
}

/// Aplica uma alteração a uma série e devolve o plano. Não valida limites externos (o período
/// do vínculo, por exemplo): para isso use [`validar_cobertura`] ou [`validar_dentro`] sobre
/// `plano.resultado`.
pub fn planejar<K, T>(atuais: &[Linha<K, T>], alteracao: Alteracao<K, T>) -> Result<Plano<K, T>, ErroVigencia>
where
    K: Clone + PartialEq,
    T: Clone + PartialEq,
{
    let linhas = ordenar(atuais);
    let e_mudanca = alteracao.e_mudanca();
    let (e_periodo, data_periodo) = match &alteracao {
        Alteracao::Periodo { inicio, .. } => (true, Some(*inicio)),
        _ => (false, None),
    };
    let mut novas: Vec<Linha<K, T>> = Vec::with_capacity(linhas.len() + 1);

    match alteracao {
        Alteracao::Mudanca { data, valor } | Alteracao::Correcao { data, valor } => {
            let vigente = linhas.iter().position(|l| l.vigencia.contem(data));
            match vigente {
                Some(i) => {
                    let r = &linhas[i];
                    if valor.as_ref() == Some(&r.valor) {
                        return Err(ErroVigencia::ValorIgual { data });
                    }
                    if e_mudanca && r.vigencia.inicio == data {
                        return Err(ErroVigencia::MudancaNoInicio { data });
                    }
                    for (j, l) in linhas.iter().enumerate() {
                        if j != i {
                            novas.push(l.clone());
                            continue;
                        }
                        if l.vigencia.inicio == data {
                            // Correção no lugar (ou remoção, se o valor novo é "nenhum").
                            if let Some(v) = valor.clone() {
                                novas.push(Linha { id: l.id.clone(), vigencia: l.vigencia, valor: v });
                            }
                        } else {
                            novas.push(Linha {
                                id: l.id.clone(),
                                vigencia: Vigencia { inicio: l.vigencia.inicio, fim: Some(data) },
                                valor: l.valor.clone(),
                            });
                            if let Some(v) = valor.clone() {
                                novas.push(Linha {
                                    id: None,
                                    vigencia: Vigencia { inicio: data, fim: l.vigencia.fim },
                                    valor: v,
                                });
                            }
                        }
                    }
                }
                None => {
                    let v = valor.ok_or(ErroVigencia::NadaVigente { data })?;
                    let proxima = linhas.iter().map(|l| l.vigencia.inicio).filter(|i| *i > data).min();
                    novas.extend(linhas.iter().cloned());
                    novas.push(Linha {
                        id: None,
                        vigencia: Vigencia { inicio: data, fim: proxima },
                        valor: v,
                    });
                }
            }
        }
        Alteracao::Periodo { inicio, fim, valor } => {
            // Confere `fim > inicio` antes de cortar qualquer coisa.
            Vigencia::nova(inicio, fim)?;
            for l in &linhas {
                let v = l.vigencia;
                // O pedaço antes do período mantém o id; o pedaço depois, quando a linha foi
                // partida ao meio, vira linha nova.
                let tem_antes = v.inicio < inicio;
                if tem_antes {
                    novas.push(Linha {
                        id: l.id.clone(),
                        vigencia: Vigencia {
                            inicio: v.inicio,
                            fim: Some(v.fim.map_or(inicio, |f| f.min(inicio))),
                        },
                        valor: l.valor.clone(),
                    });
                }
                if let Some(fim) = fim
                    && v.fim.is_none_or(|f| f > fim)
                {
                    novas.push(Linha {
                        id: if tem_antes { None } else { l.id.clone() },
                        vigencia: Vigencia { inicio: v.inicio.max(fim), fim: v.fim },
                        valor: l.valor.clone(),
                    });
                }
            }
            if let Some(valor) = valor {
                novas.push(Linha { id: None, vigencia: Vigencia { inicio, fim }, valor });
            }
        }
        Alteracao::MoverInicio { id, inicio } => {
            let i = linhas
                .iter()
                .position(|l| l.id.as_ref() == Some(&id))
                .ok_or(ErroVigencia::LinhaInexistente)?;
            let b = &linhas[i];
            if b.vigencia.inicio == inicio {
                return Err(ErroVigencia::ValorIgual { data: inicio });
            }
            if b.vigencia.fim.is_some_and(|f| inicio >= f) {
                return Err(ErroVigencia::FronteiraInvalida { data: inicio });
            }
            let anterior = linhas.iter().position(|l| l.vigencia.fim == Some(b.vigencia.inicio));
            if let Some(a) = anterior
                && inicio <= linhas[a].vigencia.inicio
            {
                return Err(ErroVigencia::FronteiraInvalida { data: inicio });
            }
            for (j, l) in linhas.iter().enumerate() {
                let mut l = l.clone();
                if j == i {
                    l.vigencia.inicio = inicio;
                } else if Some(j) == anterior {
                    l.vigencia.fim = Some(inicio);
                }
                novas.push(l);
            }
        }
        Alteracao::Editar { id, vigencia, valor } => {
            let i = linhas
                .iter()
                .position(|l| l.id.as_ref() == Some(&id))
                .ok_or(ErroVigencia::LinhaInexistente)?;
            if linhas[i].vigencia == vigencia && valor.as_ref().is_none_or(|v| *v == linhas[i].valor) {
                return Err(ErroVigencia::ValorIgual { data: vigencia.inicio });
            }
            for (j, l) in linhas.iter().enumerate() {
                let mut l = l.clone();
                if j == i {
                    l.vigencia = vigencia;
                    if let Some(v) = valor.clone() {
                        l.valor = v;
                    }
                }
                novas.push(l);
            }
        }
        Alteracao::Excluir { id, lacuna } => {
            let i = linhas
                .iter()
                .position(|l| l.id.as_ref() == Some(&id))
                .ok_or(ErroVigencia::LinhaInexistente)?;
            let b = linhas[i].vigencia;
            for (j, l) in linhas.iter().enumerate() {
                if j == i {
                    continue;
                }
                let mut l = l.clone();
                match lacuna {
                    Lacuna::Anterior if l.vigencia.fim == Some(b.inicio) => l.vigencia.fim = b.fim,
                    Lacuna::Seguinte if b.fim == Some(l.vigencia.inicio) => l.vigencia.inicio = b.inicio,
                    _ => {}
                }
                novas.push(l);
            }
        }
        Alteracao::Substituir { linhas: finais } => {
            for l in &finais {
                if let Some(id) = &l.id
                    && !linhas.iter().any(|a| a.id.as_ref() == Some(id))
                {
                    return Err(ErroVigencia::LinhaInexistente);
                }
            }
            novas.extend(finais);
        }
        Alteracao::Remover { id } => {
            let i = linhas
                .iter()
                .position(|l| l.id.as_ref() == Some(&id))
                .ok_or(ErroVigencia::LinhaInexistente)?;
            let b = linhas[i].vigencia;
            for (j, l) in linhas.iter().enumerate() {
                if j == i {
                    continue;
                }
                let mut l = l.clone();
                if l.vigencia.fim == Some(b.inicio) {
                    l.vigencia.fim = b.fim;
                }
                novas.push(l);
            }
        }
    }

    novas.sort_by_key(|l| l.vigencia.inicio);
    for l in &novas {
        Vigencia::nova(l.vigencia.inicio, l.vigencia.fim)?;
    }
    let resultado = normalizar(novas);
    validar_sem_sobreposicao(&resultado.iter().map(|l| l.vigencia).collect::<Vec<_>>())?;
    if e_periodo
        && resultado.len() == linhas.len()
        && resultado.iter().zip(&linhas).all(|(a, b)| a.vigencia == b.vigencia && a.valor == b.valor)
    {
        return Err(ErroVigencia::ValorIgual { data: data_periodo.expect("período") });
    }
    let passos = diferenca(&linhas, &resultado);
    Ok(Plano { resultado, passos })
}

/// Passos que levam de `antes` a `depois`, na ordem segura para os triggers de não sobreposição.
fn diferenca<K: Clone + PartialEq, T: Clone + PartialEq>(
    antes: &[Linha<K, T>],
    depois: &[Linha<K, T>],
) -> Vec<Passo<K, T>> {
    let mut remocoes = Vec::new();
    let mut encolhimentos = Vec::new();
    let mut ajustes = Vec::new();
    let mut insercoes = Vec::new();
    for a in antes {
        let Some(id) = &a.id else { continue };
        match depois.iter().find(|d| d.id.as_ref() == Some(id)) {
            None => remocoes.push(Passo::Remover { id: id.clone() }),
            Some(d) if d.vigencia == a.vigencia && d.valor == a.valor => {}
            Some(d) => {
                let passo = Passo::Ajustar { id: id.clone(), vigencia: d.vigencia, valor: d.valor.clone() };
                if d.vigencia.dentro_de(&a.vigencia) {
                    encolhimentos.push(passo);
                } else {
                    ajustes.push(passo);
                }
            }
        }
    }
    for d in depois.iter().filter(|d| d.id.is_none()) {
        insercoes.push(Passo::Inserir { vigencia: d.vigencia, valor: d.valor.clone() });
    }
    remocoes.into_iter().chain(encolhimentos).chain(ajustes).chain(insercoes).collect()
}

/// A série precisa cobrir exatamente `[inicio, fim)`, sem buracos (ex.: o cargo durante o vínculo).
pub fn validar_cobertura<K, T>(
    linhas: &[Linha<K, T>],
    inicio: Date,
    fim: Option<Date>,
) -> Result<(), ErroVigencia>
where
    K: Clone,
    T: Clone,
{
    let linhas = ordenar(linhas);
    let Some(primeira) = linhas.first() else {
        return Err(ErroVigencia::SemValor { inicio });
    };
    if primeira.vigencia.inicio < inicio {
        return Err(ErroVigencia::AntesDoInicio { data: primeira.vigencia.inicio, inicio });
    }
    if primeira.vigencia.inicio > inicio {
        return Err(ErroVigencia::Buraco { de: inicio, ate: Some(primeira.vigencia.inicio) });
    }
    for par in linhas.windows(2) {
        match par[0].vigencia.fim {
            None => return Err(ErroVigencia::Sobreposicao { a: par[0].vigencia, b: par[1].vigencia }),
            Some(f) if f < par[1].vigencia.inicio => {
                return Err(ErroVigencia::Buraco { de: f, ate: Some(par[1].vigencia.inicio) });
            }
            Some(f) if f > par[1].vigencia.inicio => {
                return Err(ErroVigencia::Sobreposicao { a: par[0].vigencia, b: par[1].vigencia });
            }
            Some(_) => {}
        }
    }
    let ultima = linhas.last().expect("há ao menos uma").vigencia;
    match (ultima.fim, fim) {
        (None, None) => Ok(()),
        (Some(u), None) => Err(ErroVigencia::Buraco { de: u, ate: None }),
        (None, Some(_)) => Err(ErroVigencia::ForaDoPeriodo { data: ultima.inicio }),
        (Some(u), Some(f)) if u < f => Err(ErroVigencia::Buraco { de: u, ate: Some(f) }),
        (Some(u), Some(f)) if u > f => Err(ErroVigencia::ForaDoPeriodo { data: f }),
        _ => Ok(()),
    }
}

/// Toda linha precisa caber em `[inicio, fim)`; buracos são permitidos (ex.: exceção de salário).
pub fn validar_dentro<K, T>(
    linhas: &[Linha<K, T>],
    inicio: Date,
    fim: Option<Date>,
) -> Result<(), ErroVigencia> {
    let periodo = Vigencia { inicio, fim };
    for l in linhas {
        if l.vigencia.inicio < inicio {
            return Err(ErroVigencia::AntesDoInicio { data: l.vigencia.inicio, inicio });
        }
        if !l.vigencia.dentro_de(&periodo) {
            let data = if l.vigencia.inicio < inicio { l.vigencia.inicio } else { fim.unwrap_or(inicio) };
            return Err(ErroVigencia::ForaDoPeriodo { data });
        }
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;
    use time::macros::date;

    #[test]
    fn intervalo_meio_aberto() {
        let v = Vigencia::nova(date!(2026 - 01 - 01), Some(date!(2026 - 02 - 01))).unwrap();
        assert!(v.contem(date!(2026 - 01 - 01)));
        assert!(v.contem(date!(2026 - 01 - 31)));
        assert!(!v.contem(date!(2026 - 02 - 01)));
        assert!(!v.contem(date!(2025 - 12 - 31)));
        assert!(Vigencia::aberta(date!(2026 - 01 - 01)).contem(date!(2099 - 01 - 01)));
    }

    #[test]
    fn recusa_fim_antes_ou_igual_ao_inicio() {
        let d = date!(2026 - 01 - 01);
        assert!(Vigencia::nova(d, Some(d)).is_err());
        assert!(Vigencia::nova(d, Some(date!(2025 - 12 - 31))).is_err());
    }

    #[test]
    fn intervalos_encostados_nao_se_sobrepoem() {
        let a = Vigencia::nova(date!(2026 - 01 - 01), Some(date!(2026 - 02 - 01))).unwrap();
        let b = Vigencia::aberta(date!(2026 - 02 - 01));
        assert!(!a.sobrepoe(&b));
        assert!(validar_sem_sobreposicao(&[b, a]).is_ok());
    }

    #[test]
    fn detecta_sobreposicao_com_vigencia_aberta() {
        let a = Vigencia::aberta(date!(2026 - 01 - 01));
        let b = Vigencia::aberta(date!(2026 - 06 - 01));
        assert!(a.sobrepoe(&b));
        assert!(validar_sem_sobreposicao(&[a, b]).is_err());
    }

    #[test]
    fn mudanca_fecha_e_abre() {
        let atual = Vigencia::aberta(date!(2025 - 01 - 01));
        let (encerrada, nova) = atual.mudar_em(date!(2026 - 01 - 01)).unwrap();
        assert_eq!(encerrada.fim, Some(date!(2026 - 01 - 01)));
        assert_eq!(nova, Vigencia::aberta(date!(2026 - 01 - 01)));
        assert!(validar_sem_sobreposicao(&[encerrada, nova]).is_ok());
        assert!(atual.mudar_em(date!(2025 - 01 - 01)).is_err());
    }

    #[test]
    fn busca_o_valor_vigente() {
        // Valores fictícios de parâmetro, só para o teste.
        let historico = [
            (Vigencia::nova(date!(2025 - 01 - 01), Some(date!(2026 - 01 - 01))).unwrap(), 100),
            (Vigencia::aberta(date!(2026 - 01 - 01)), 200),
        ];
        assert_eq!(vigente_em(&historico, date!(2025 - 07 - 15)), Some(&100));
        assert_eq!(vigente_em(&historico, date!(2026 - 01 - 01)), Some(&200));
        assert_eq!(vigente_em(&historico, date!(2024 - 12 - 31)), None);
    }

    // ----- helper -----

    type L = Linha<u32, &'static str>;

    fn l(id: u32, inicio: Date, fim: Option<Date>, valor: &'static str) -> L {
        Linha::existente(id, Vigencia { inicio, fim }, valor)
    }

    fn resumo(p: &Plano<u32, &'static str>) -> Vec<(Option<u32>, Date, Option<Date>, &'static str)> {
        p.resultado.iter().map(|l| (l.id, l.vigencia.inicio, l.vigencia.fim, l.valor)).collect()
    }

    const JAN: Date = date!(2026 - 01 - 01);
    const FEV: Date = date!(2026 - 02 - 01);
    const MAR: Date = date!(2026 - 03 - 01);
    const ABR: Date = date!(2026 - 04 - 01);

    #[test]
    fn mudanca_divide_a_linha_vigente() {
        let atuais = [l(1, JAN, None, "cuidador")];
        let p = planejar(&atuais, Alteracao::Mudanca { data: MAR, valor: Some("técnico") }).unwrap();
        assert_eq!(resumo(&p), [(Some(1), JAN, Some(MAR), "cuidador"), (None, MAR, None, "técnico")]);
        assert_eq!(
            p.passos,
            [
                Passo::Ajustar {
                    id: 1,
                    vigencia: Vigencia { inicio: JAN, fim: Some(MAR) },
                    valor: "cuidador"
                },
                Passo::Inserir { vigencia: Vigencia::aberta(MAR), valor: "técnico" },
            ]
        );
    }

    #[test]
    fn mudanca_agendada_e_mudanca_antes_dela() {
        // Hoje vale "cuidador"; em abril está agendado "técnico". Uma mudança em fevereiro
        // divide a linha de janeiro e preserva a agendada.
        let atuais = [l(1, JAN, Some(ABR), "cuidador"), l(2, ABR, None, "técnico")];
        let p = planejar(&atuais, Alteracao::Mudanca { data: FEV, valor: Some("auxiliar") }).unwrap();
        assert_eq!(
            resumo(&p),
            [
                (Some(1), JAN, Some(FEV), "cuidador"),
                (None, FEV, Some(ABR), "auxiliar"),
                (Some(2), ABR, None, "técnico"),
            ]
        );
    }

    #[test]
    fn mudanca_recusa_mesmo_valor_e_data_de_inicio() {
        let atuais = [l(1, JAN, None, "cuidador")];
        assert_eq!(
            planejar(&atuais, Alteracao::Mudanca { data: MAR, valor: Some("cuidador") }),
            Err(ErroVigencia::ValorIgual { data: MAR })
        );
        assert_eq!(
            planejar(&atuais, Alteracao::Mudanca { data: JAN, valor: Some("técnico") }),
            Err(ErroVigencia::MudancaNoInicio { data: JAN })
        );
    }

    #[test]
    fn correcao_no_lugar() {
        let atuais = [l(1, JAN, Some(MAR), "cuidador"), l(2, MAR, None, "técnico")];
        let p = planejar(&atuais, Alteracao::Correcao { data: MAR, valor: Some("enfermeiro") }).unwrap();
        assert_eq!(resumo(&p), [(Some(1), JAN, Some(MAR), "cuidador"), (Some(2), MAR, None, "enfermeiro")]);
        assert_eq!(p.passos.len(), 1);
    }

    #[test]
    fn correcao_que_move_a_fronteira_para_tras() {
        // O cargo mudou em março, mas o certo era fevereiro.
        let atuais = [l(1, JAN, Some(MAR), "cuidador"), l(2, MAR, None, "técnico")];
        let p = planejar(&atuais, Alteracao::Correcao { data: FEV, valor: Some("técnico") }).unwrap();
        assert_eq!(resumo(&p), [(Some(1), JAN, Some(FEV), "cuidador"), (Some(2), FEV, None, "técnico")]);
        // Encolhe a primeira antes de esticar a segunda: o trigger nunca vê sobreposição.
        assert_eq!(
            p.passos,
            [
                Passo::Ajustar {
                    id: 1,
                    vigencia: Vigencia { inicio: JAN, fim: Some(FEV) },
                    valor: "cuidador"
                },
                Passo::Ajustar { id: 2, vigencia: Vigencia::aberta(FEV), valor: "técnico" },
            ]
        );
    }

    #[test]
    fn mover_inicio_para_frente_e_para_tras() {
        let atuais = [l(1, JAN, Some(MAR), "cuidador"), l(2, MAR, None, "técnico")];
        let p = planejar(&atuais, Alteracao::MoverInicio { id: 2, inicio: ABR }).unwrap();
        assert_eq!(resumo(&p), [(Some(1), JAN, Some(ABR), "cuidador"), (Some(2), ABR, None, "técnico")]);
        // A linha que encolhe (2) vem antes da que estica (1).
        assert!(matches!(p.passos[0], Passo::Ajustar { id: 2, .. }));

        let p = planejar(&atuais, Alteracao::MoverInicio { id: 2, inicio: FEV }).unwrap();
        assert_eq!(resumo(&p), [(Some(1), JAN, Some(FEV), "cuidador"), (Some(2), FEV, None, "técnico")]);

        assert_eq!(
            planejar(&atuais, Alteracao::MoverInicio { id: 2, inicio: JAN }),
            Err(ErroVigencia::FronteiraInvalida { data: JAN })
        );
        assert_eq!(
            planejar(&atuais, Alteracao::MoverInicio { id: 9, inicio: FEV }),
            Err(ErroVigencia::LinhaInexistente)
        );
    }

    #[test]
    fn remover_cancela_a_agendada() {
        let atuais = [l(1, JAN, Some(ABR), "cuidador"), l(2, ABR, None, "técnico")];
        let p = planejar(&atuais, Alteracao::Remover { id: 2 }).unwrap();
        assert_eq!(resumo(&p), [(Some(1), JAN, None, "cuidador")]);
        assert_eq!(
            p.passos,
            [
                Passo::Remover { id: 2 },
                Passo::Ajustar { id: 1, vigencia: Vigencia::aberta(JAN), valor: "cuidador" },
            ]
        );
    }

    #[test]
    fn valor_nenhum_fecha_a_serie_e_buraco_e_preenchido() {
        // Exceção de salário: série com intervalos vazios.
        let atuais = [l(1, JAN, None, "exceção")];
        let p = planejar(&atuais, Alteracao::Mudanca { data: MAR, valor: None }).unwrap();
        assert_eq!(resumo(&p), [(Some(1), JAN, Some(MAR), "exceção")]);
        assert_eq!(
            planejar(&p.resultado, Alteracao::Mudanca { data: ABR, valor: None }),
            Err(ErroVigencia::NadaVigente { data: ABR })
        );
        // Abrir de novo depois do buraco.
        let p2 = planejar(&p.resultado, Alteracao::Mudanca { data: ABR, valor: Some("outra") }).unwrap();
        assert_eq!(resumo(&p2), [(Some(1), JAN, Some(MAR), "exceção"), (None, ABR, None, "outra")]);
        // Preencher o buraco com o mesmo valor da linha seguinte junta as duas.
        let com_id: Vec<L> = p2
            .resultado
            .iter()
            .enumerate()
            .map(|(i, x)| Linha { id: Some(i as u32 + 1), ..x.clone() })
            .collect();
        let p3 = planejar(&com_id, Alteracao::Mudanca { data: MAR, valor: Some("outra") }).unwrap();
        assert_eq!(resumo(&p3), [(Some(1), JAN, Some(MAR), "exceção"), (Some(2), MAR, None, "outra")]);
    }

    #[test]
    fn cobertura_detecta_buraco_fronteira_e_excesso() {
        let ok = [l(1, JAN, Some(MAR), "a"), l(2, MAR, None, "b")];
        assert!(validar_cobertura(&ok, JAN, None).is_ok());
        assert_eq!(
            validar_cobertura(&ok, FEV, None),
            Err(ErroVigencia::AntesDoInicio { data: JAN, inicio: FEV })
        );
        assert_eq!(validar_cobertura(&ok, JAN, Some(ABR)), Err(ErroVigencia::ForaDoPeriodo { data: MAR }));

        let buraco = [l(1, JAN, Some(FEV), "a"), l(2, MAR, None, "b")];
        let e = validar_cobertura(&buraco, JAN, None).unwrap_err();
        assert_eq!(e, ErroVigencia::Buraco { de: FEV, ate: Some(MAR) });
        assert_eq!(e.to_string(), "ficaria sem valor de 01/02/2026 a 28/02/2026");

        let curta = [l(1, FEV, Some(MAR), "a")];
        assert_eq!(
            validar_cobertura(&curta, JAN, Some(MAR)),
            Err(ErroVigencia::Buraco { de: JAN, ate: Some(FEV) })
        );
        assert_eq!(
            validar_cobertura(&curta, FEV, Some(ABR)),
            Err(ErroVigencia::Buraco { de: MAR, ate: Some(ABR) })
        );
        assert!(validar_cobertura(&curta, FEV, Some(MAR)).is_ok());
        assert_eq!(
            validar_cobertura::<u32, &str>(&[], JAN, None),
            Err(ErroVigencia::SemValor { inicio: JAN })
        );
        assert_eq!(
            validar_cobertura(&[l(1, JAN, Some(FEV), "a")], JAN, None).unwrap_err().to_string(),
            "ficaria sem valor a partir de 01/02/2026"
        );
    }

    #[test]
    fn dentro_do_periodo() {
        let linhas = [l(1, FEV, Some(MAR), "x")];
        assert!(validar_dentro(&linhas, JAN, None).is_ok());
        assert!(validar_dentro(&linhas, JAN, Some(MAR)).is_ok());
        assert!(validar_dentro(&linhas, MAR, None).is_err());
        assert!(validar_dentro(&[l(1, FEV, None, "x")], JAN, Some(MAR)).is_err());
    }

    // ----- período retroativo -----

    #[test]
    fn periodo_no_comeco_da_serie() {
        let atuais = [l(1, JAN, None, "técnico")];
        let p =
            planejar(&atuais, Alteracao::Periodo { inicio: JAN, fim: Some(MAR), valor: Some("auxiliar") })
                .unwrap();
        assert_eq!(resumo(&p), [(None, JAN, Some(MAR), "auxiliar"), (Some(1), MAR, None, "técnico")]);
    }

    #[test]
    fn periodo_no_meio_parte_a_linha_e_o_depois_continua_valendo() {
        let atuais = [l(1, JAN, None, "técnico")];
        let p =
            planejar(&atuais, Alteracao::Periodo { inicio: FEV, fim: Some(MAR), valor: Some("auxiliar") })
                .unwrap();
        assert_eq!(
            resumo(&p),
            [
                (Some(1), JAN, Some(FEV), "técnico"),
                (None, FEV, Some(MAR), "auxiliar"),
                (None, MAR, None, "técnico")
            ]
        );
        // Ordem segura: o encolhimento da linha 1 vem antes das inserções.
        assert!(matches!(p.passos[0], Passo::Ajustar { id: 1, .. }));
        assert_eq!(p.passos.len(), 3);
    }

    #[test]
    fn periodo_cobrindo_varias_linhas_remove_as_do_meio() {
        let atuais = [l(1, JAN, Some(FEV), "a"), l(2, FEV, Some(MAR), "b"), l(3, MAR, None, "c")];
        let p = planejar(
            &atuais,
            Alteracao::Periodo {
                inicio: date!(2026 - 01 - 15),
                fim: Some(date!(2026 - 03 - 15)),
                valor: Some("x"),
            },
        )
        .unwrap();
        assert_eq!(
            resumo(&p),
            [
                (Some(1), JAN, Some(date!(2026 - 01 - 15)), "a"),
                (None, date!(2026 - 01 - 15), Some(date!(2026 - 03 - 15)), "x"),
                (Some(3), date!(2026 - 03 - 15), None, "c"),
            ]
        );
        assert!(p.passos.contains(&Passo::Remover { id: 2 }));
    }

    #[test]
    fn periodo_funde_com_vizinhos_de_mesmo_valor() {
        let atuais = [l(1, JAN, Some(MAR), "a"), l(2, MAR, None, "b")];
        // Pintar março com "a" encosta em janeiro-fevereiro: uma linha só até abril.
        let p =
            planejar(&atuais, Alteracao::Periodo { inicio: MAR, fim: Some(ABR), valor: Some("a") }).unwrap();
        assert_eq!(resumo(&p), [(Some(1), JAN, Some(ABR), "a"), (Some(2), ABR, None, "b")]);
    }

    #[test]
    fn periodo_aberto_vale_ate_hoje_e_apaga_o_que_vinha_depois() {
        let atuais = [l(1, JAN, Some(MAR), "a"), l(2, MAR, None, "b")];
        let p = planejar(&atuais, Alteracao::Periodo { inicio: FEV, fim: None, valor: Some("c") }).unwrap();
        assert_eq!(resumo(&p), [(Some(1), JAN, Some(FEV), "a"), (None, FEV, None, "c")]);
        assert!(p.passos.contains(&Passo::Remover { id: 2 }));
    }

    #[test]
    fn periodo_igual_ao_existente_nao_muda_nada() {
        let atuais = [l(1, JAN, Some(MAR), "a"), l(2, MAR, None, "b")];
        assert_eq!(
            planejar(&atuais, Alteracao::Periodo { inicio: FEV, fim: Some(MAR), valor: Some("a") })
                .unwrap_err(),
            ErroVigencia::ValorIgual { data: FEV }
        );
        assert_eq!(
            planejar(&atuais, Alteracao::Periodo { inicio: JAN, fim: Some(MAR), valor: Some("a") })
                .unwrap_err(),
            ErroVigencia::ValorIgual { data: JAN }
        );
    }

    #[test]
    fn periodo_recusa_fim_antes_do_inicio_e_deixa_valor_nenhum_abrir_buraco() {
        let atuais = [l(1, JAN, None, "a")];
        assert!(matches!(
            planejar(&atuais, Alteracao::Periodo { inicio: MAR, fim: Some(FEV), valor: Some("b") }),
            Err(ErroVigencia::FimAntesDoInicio { .. })
        ));
        let p = planejar(&atuais, Alteracao::Periodo { inicio: FEV, fim: Some(MAR), valor: None }).unwrap();
        assert_eq!(resumo(&p), [(Some(1), JAN, Some(FEV), "a"), (None, MAR, None, "a")]);
    }

    #[test]
    fn periodo_fora_do_vinculo_e_erro_na_validacao_do_resultado() {
        // Vínculo de fev a mai: um período que começa em janeiro sai do vínculo.
        let atuais = [l(1, FEV, Some(date!(2026 - 05 - 01)), "a")];
        let p =
            planejar(&atuais, Alteracao::Periodo { inicio: JAN, fim: Some(MAR), valor: Some("b") }).unwrap();
        assert_eq!(
            validar_dentro(&p.resultado, FEV, Some(date!(2026 - 05 - 01))),
            Err(ErroVigencia::AntesDoInicio { data: JAN, inicio: FEV })
        );
        assert_eq!(
            validar_cobertura(&p.resultado, FEV, Some(date!(2026 - 05 - 01))),
            Err(ErroVigencia::AntesDoInicio { data: JAN, inicio: FEV })
        );
    }
}
