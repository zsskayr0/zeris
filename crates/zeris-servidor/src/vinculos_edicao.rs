//! D53: edição livre de vínculos e das linhas de suas séries. Filho de `pessoas` (usa o que é
//! privado lá).
//!
//! - `editar_vinculo`: tipo, admissão, encerramento (reabrir, mudar a data, desconhecido),
//!   com as séries acompanhando e a lista do que será apagado antes de apagar (I7).
//! - `excluir_vinculo`: só o que não tem uso; com uso, recusa e lista.
//! - `substituir_serie`: a lista final de linhas de uma série, validando só o resultado.
//! - `ajustar_linha_ampla` / `excluir_linha`: editar no lugar e excluir escolhendo a lacuna.
//! - `conferir_sem_sobreposicao`: CLT, informal e contrato da mesma pessoa nunca coincidem.

use super::*;
use zeris_dominio::vigencia::{Lacuna, Linha};

/// As séries que pertencem ao vínculo, na ordem em que aparecem na tela.
const SERIES: [Serie; 5] = [
    Serie::VinculoCargo,
    Serie::VinculoEscala,
    Serie::VinculoSalarioExcecao,
    Serie::VinculoDepartamento,
    Serie::VinculoElegibilidade,
];

fn rotulo_serie(s: Serie) -> &'static str {
    match s {
        Serie::VinculoCargo => "cargo",
        Serie::VinculoEscala => "escala",
        Serie::VinculoSalarioExcecao => "salário individual",
        Serie::VinculoDepartamento => "departamento",
        Serie::VinculoElegibilidade => "benefícios",
        Serie::CargoSalario => "salário do cargo",
        Serie::EquipeAncora => "âncora da equipe",
        Serie::EquipeLider => "líder da equipe",
    }
}

/// "07/03/2019–17/08/2019" (último dia inclusive) ou "14/01/2024 em diante".
fn periodo_texto(inicio: Date, fim_exclusivo: Option<Date>) -> String {
    let de = if inicio == inicio_a_confirmar() { "admissão a confirmar".to_string() } else { br(inicio) };
    match fim_exclusivo.and_then(Date::previous_day) {
        Some(f) => format!("{de}–{}", br(f)),
        None => format!("{de} em diante"),
    }
}

/// "linha de cargo Auxiliar (07/03/2019–17/08/2019)".
pub(crate) fn linha_texto(cat: &Catalogo, serie: Serie, l: &LinhaSerie) -> String {
    format!(
        "linha de {} {} ({})",
        rotulo_serie(serie),
        cat.texto_valor(serie, &l.valor),
        periodo_texto(l.vigencia.inicio, l.vigencia.fim)
    )
}

fn linha_json(cat: &Catalogo, serie: Serie, l: &LinhaSerie) -> Value {
    json!({
        "serie": serie.tabela(),
        "id": l.id,
        "inicio": formatar_data(l.vigencia.inicio),
        "fim": l.vigencia.fim.map(formatar_data),
        "valor": cat.texto_valor(serie, &l.valor),
        "texto": linha_texto(cat, serie, l),
    })
}

// =============================================================================================
// Sobreposição (I4)
// =============================================================================================

fn tipos_que_nao_se_sobrepoem(t: TipoVinculo) -> bool {
    matches!(t, TipoVinculo::Clt | TipoVinculo::Informal | TipoVinculo::Contrato)
}

fn datas_json(d: &DatasVinculo) -> Value {
    json!({
        "inicio": d.inicio.map(formatar_data),
        "encerramento": d.encerramento.map(formatar_data),
        "encerramento_desconhecido": d.encerramento_desconhecido,
        "ultima_informacao": d.ultima_informacao.map(formatar_data),
    })
}

fn periodo_do_vinculo_texto(d: &DatasVinculo) -> String {
    let de = d.inicio.map_or("admissão a confirmar".to_string(), br);
    if let Some(e) = d.encerramento {
        format!("{de}–{}", br(e))
    } else if d.encerramento_desconhecido {
        match d.ultima_informacao {
            Some(u) => format!("{de}, desligado sem data (última informação {})", br(u)),
            None => format!("{de}, desligado sem data"),
        }
    } else {
        format!("{de} em diante")
    }
}

/// CLT, informal e contrato da mesma pessoa nunca se sobrepõem no tempo (D53). O externo de extra
/// convive com qualquer um. Recusa com a oferta de encurtar o outro quando dá para resolver assim.
pub(crate) fn conferir_sem_sobreposicao(
    conn: &Connection,
    pessoa_id: &str,
    exceto: Option<&str>,
    tipo: TipoVinculo,
    datas: &DatasVinculo,
) -> Result<(), Erro> {
    if !tipos_que_nao_se_sobrepoem(tipo) {
        return Ok(());
    }
    for o in carregar_vinculos(conn, Some(pessoa_id))? {
        if Some(o.id.as_str()) == exceto || !tipos_que_nao_se_sobrepoem(o.tipo) || !datas.sobrepoe(&o.datas) {
            continue;
        }
        let ajuste = match (o.datas.inicio, datas.inicio) {
            (Some(oi), Some(ni)) if oi < ni => ni.previous_day().map(formatar_data),
            _ => None,
        };
        let aberto_do_mesmo_tipo = o.datas.aberto() && o.tipo == tipo;
        let periodo = periodo_do_vinculo_texto(&o.datas);
        let mut mensagem = format!(
            "este período coincide com o do vínculo {} #{} ({periodo}); CLT, informal e contrato da mesma pessoa não podem coincidir no tempo",
            rotulo_tipo(o.tipo.como_str()),
            o.matricula.map_or("?".to_string(), |m| m.to_string()),
        );
        if let Some(a) = &ajuste {
            mensagem.push_str(&format!(
                ". Encurtar o vínculo anterior para terminar em {}?",
                ler_data(a).map(br).unwrap_or_else(|_| a.clone())
            ));
        }
        return Err(Erro::ComOferta {
            codigo: if aberto_do_mesmo_tipo { "vinculo_aberto" } else { "vinculos_sobrepostos" },
            mensagem,
            dados: json!({
                "vinculo": {
                    "id": o.id,
                    "tipo": o.tipo.como_str(),
                    "matricula": o.matricula,
                    "datas": datas_json(&o.datas),
                },
                "ajuste": ajuste.map(|a| json!({ "encurtar_vinculo_ate": a })),
            }),
            conflito: true,
        });
    }
    Ok(())
}

/// Pares de vínculos de uma mesma pessoa que já se sobrepõem (legado). Só matrícula e tipo.
pub fn vinculos_sobrepostos(conn: &Connection) -> Result<Vec<String>, Erro> {
    let mut por_pessoa: std::collections::BTreeMap<String, Vec<VinculoBd>> = Default::default();
    for v in carregar_vinculos(conn, None)? {
        if tipos_que_nao_se_sobrepoem(v.tipo) {
            por_pessoa.entry(v.pessoa_id.clone()).or_default().push(v);
        }
    }
    let mut saida = Vec::new();
    for vs in por_pessoa.values() {
        for (i, a) in vs.iter().enumerate() {
            for b in &vs[i + 1..] {
                if a.datas.sobrepoe(&b.datas) {
                    let m = |v: &VinculoBd| v.matricula.map_or("?".to_string(), |m| format!("#{m}"));
                    saida.push(format!(
                        "{} {} ({}) × {} {} ({})",
                        rotulo_tipo(a.tipo.como_str()),
                        m(a),
                        periodo_do_vinculo_texto(&a.datas),
                        rotulo_tipo(b.tipo.como_str()),
                        m(b),
                        periodo_do_vinculo_texto(&b.datas),
                    ));
                }
            }
        }
    }
    saida.sort();
    Ok(saida)
}

// =============================================================================================
// Editar o vínculo
// =============================================================================================

/// As datas do vínculo, como a tela as mostra: o bloco inteiro é substituído de uma vez.
#[derive(Debug, Clone, Default, Deserialize, Serialize, utoipa::ToSchema)]
pub struct DatasEditadas {
    /// Admissão. `null`: ainda a confirmar.
    #[serde(default)]
    pub inicio: Option<String>,
    /// Último dia do vínculo. `null` com `encerramento_desconhecido` falso: vínculo aberto.
    #[serde(default)]
    pub encerramento: Option<String>,
    /// Desligado sem saber quando. Exclui `encerramento`.
    #[serde(default)]
    pub encerramento_desconhecido: bool,
    /// Com `encerramento_desconhecido`: último dia em que se sabe que a pessoa estava ativa.
    /// Só vale o que for informado aqui; nada é deduzido de outras datas.
    #[serde(default)]
    pub ultima_informacao: Option<String>,
    /// Motivo do desligamento (opcional).
    #[serde(default)]
    pub motivo_encerramento: Option<String>,
}

fn converter_datas(d: &DatasEditadas) -> Result<(DatasVinculo, Option<String>), Erro> {
    let inicio = data_opcional(d.inicio.as_deref(), "admissão")?;
    let encerramento = data_opcional(d.encerramento.as_deref(), "encerramento")?;
    let ultima = data_opcional(d.ultima_informacao.as_deref(), "última informação")?;
    if encerramento.is_some() && d.encerramento_desconhecido {
        return Err(Erro::Invalido("informe o encerramento ou marque como desconhecido, não os dois".into()));
    }
    if ultima.is_some() && !d.encerramento_desconhecido {
        return Err(Erro::Invalido("a última informação só vale para desligado sem data".into()));
    }
    if let (Some(i), Some(e)) = (inicio, encerramento)
        && e < i
    {
        return Err(Erro::Invalido("o encerramento não pode ser antes da admissão".into()));
    }
    if let (Some(i), Some(u)) = (inicio, ultima)
        && u < i
    {
        return Err(Erro::Invalido("a última informação não pode ser antes da admissão".into()));
    }
    let motivo = opcional(d.motivo_encerramento.as_deref(), 500, "o motivo do desligamento")?
        .filter(|_| encerramento.is_some() || d.encerramento_desconhecido);
    Ok((
        DatasVinculo {
            inicio,
            encerramento,
            encerramento_desconhecido: d.encerramento_desconhecido,
            ultima_informacao: ultima,
        },
        motivo,
    ))
}

/// Resultado do ajuste automático de uma série ao novo período do vínculo.
struct Recorte {
    mantidas: Vec<LinhaSerie>,
    apagadas: Vec<LinhaSerie>,
}

/// Leva as linhas ao novo período do vínculo: a que começava na admissão acompanha a admissão,
/// as que terminavam onde o vínculo terminava acompanham o fim, o que passa de um lado ou do
/// outro é cortado e o que fica inteiro de fora é apagado.
fn recortar(
    linhas: &[LinhaSerie],
    (ini_velho, ini_novo): (Date, Date),
    (fim_velho, fim_novo): (Option<Date>, Option<Date>),
) -> Recorte {
    let mut mantidas = Vec::new();
    let mut apagadas = Vec::new();
    for l in linhas {
        let mut v = l.vigencia;
        if v.inicio == ini_velho || v.inicio < ini_novo {
            v.inicio = ini_novo;
        }
        if fim_velho.is_some() && v.fim == fim_velho {
            v.fim = fim_novo;
        }
        if let Some(f) = fim_novo
            && v.fim.is_none_or(|x| x > f)
        {
            v.fim = Some(f);
        }
        // A linha "desde a admissão" que anda para trás também é a primeira: já coberto acima.
        let some_inteira = v.fim.is_some_and(|f| f <= v.inicio);
        if some_inteira {
            apagadas.push(l.clone());
        } else {
            mantidas.push(Linha { id: l.id.clone(), vigencia: v, valor: l.valor.clone() });
        }
    }
    Recorte { mantidas, apagadas }
}

fn resumo_datas(tipo: TipoVinculo, d: &DatasVinculo) -> String {
    format!("{}, {}", rotulo_tipo(tipo.como_str()), periodo_do_vinculo_texto(d))
}

/// `PATCH /vinculos/{id}` com tipo e/ou datas. Devolve o id da pessoa.
pub(super) fn editar_vinculo(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    a: &AlteracaoCampoVinculo,
) -> Result<String, Erro> {
    let v = carregar_vinculo(tx, vinculo_id)?;
    conferir_conflito(
        tx,
        "vinculo",
        vinculo_id,
        "datas",
        a.versao,
        v.versao,
        &Value::String(resumo_datas(v.tipo, &v.datas)),
    )?;
    let motivo = opcional(a.motivo.as_deref(), 500, "o motivo")?;
    let tipo = a.tipo.unwrap_or(v.tipo);
    let (mut datas, mut motivo_enc) = match &a.datas {
        Some(d) => converter_datas(d)?,
        None => (v.datas, v.motivo_encerramento.clone()),
    };
    if !tipo.aceita_cargo_e_escala() {
        if datas.inicio.is_some() && a.datas.is_some() {
            return Err(Erro::Invalido("o vínculo externo não tem data de admissão".into()));
        }
        datas.inicio = None;
    }
    if tipo == v.tipo && datas == v.datas && motivo_enc == v.motivo_encerramento {
        return Ok(v.pessoa_id);
    }
    if tipo == TipoVinculo::Contrato && v.especialidade.is_none() {
        return Err(Erro::Invalido("o contrato exige a especialidade; informe antes de mudar o tipo".into()));
    }
    if datas.encerramento.is_none() && !datas.encerramento_desconhecido {
        motivo_enc = None;
    }
    conferir_sem_sobreposicao(tx, &v.pessoa_id, Some(vinculo_id), tipo, &datas)?;

    let virou_externo =
        tipo.aceita_cargo_e_escala() != v.tipo.aceita_cargo_e_escala() && !tipo.aceita_cargo_e_escala();
    let saiu_de_externo = !v.tipo.aceita_cargo_e_escala() && tipo.aceita_cargo_e_escala();
    if virou_externo {
        let usos = crate::vinculos_lote::usos_do_vinculo(tx, vinculo_id)?;
        if !usos.is_empty() {
            return Err(recusa_por_uso("tornar o vínculo externo", &usos));
        }
        let outro: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM vinculo WHERE pessoa_id = ?1 AND id <> ?2 AND tipo = 'externo_extra'
                              AND encerramento IS NULL AND encerramento_desconhecido = 0)",
            [&v.pessoa_id, vinculo_id],
            |r| r.get(0),
        )?;
        if outro && datas.aberto() {
            return Err(Erro::ConflitoCodigo {
                codigo: "externo_aberto",
                mensagem: "a pessoa já tem um vínculo externo aberto".into(),
            });
        }
    }

    // O que as séries perdem, antes de perder (I7).
    let ini_velho = v.datas.inicio.unwrap_or_else(inicio_a_confirmar);
    let ini_novo = datas.inicio.unwrap_or_else(inicio_a_confirmar);
    let periodos = ((ini_velho, ini_novo), (v.datas.fim_exclusivo(), datas.fim_exclusivo()));
    let periodo_mudou = ini_velho != ini_novo || periodos.1.0 != periodos.1.1;
    let cat = carregar_catalogo(tx)?;
    let mut apagar: Vec<(Serie, LinhaSerie)> = Vec::new();
    let mut novas: Vec<(Serie, Vec<LinhaSerie>)> = Vec::new();
    if virou_externo {
        for s in SERIES {
            let ls = vigencias::carregar(tx, s, vinculo_id)?;
            apagar.extend(ls.iter().cloned().map(|l| (s, l)));
            if !ls.is_empty() {
                novas.push((s, Vec::new()));
            }
        }
    } else if periodo_mudou && tipo.aceita_cargo_e_escala() {
        for s in SERIES {
            let ls = vigencias::carregar(tx, s, vinculo_id)?;
            let r = recortar(&ls, periodos.0, periodos.1);
            if r.mantidas != ls {
                apagar.extend(r.apagadas.into_iter().map(|l| (s, l)));
                novas.push((s, r.mantidas));
            }
        }
    }
    if !apagar.is_empty() && !a.confirmar {
        let itens: Vec<String> = apagar.iter().map(|(s, l)| linha_texto(&cat, *s, l)).collect();
        return Err(Erro::ComOferta {
            codigo: "confirmar_apagar",
            mensagem: format!("esta mudança apaga: {}. Confirme para seguir", itens.join("; ")),
            dados: json!({ "apagar": apagar.iter().map(|(s, l)| linha_json(&cat, *s, l)).collect::<Vec<_>>() }),
            conflito: true,
        });
    }
    if ini_novo > ini_velho {
        conferir_sem_ocorrencias_antes(tx, vinculo_id, ini_novo)?;
    }

    // Matrícula: o externo não tem; quem deixa de ser externo ganha uma.
    let mut matricula = v.matricula;
    if virou_externo {
        matricula = None;
    } else if saiu_de_externo {
        let m = match a.matricula {
            Some(m) => {
                conferir_matricula_livre(tx, m)?;
                m
            }
            None => matricula_sugerida(tx)?,
        };
        atribuir_matricula(tx, m, vinculo_id, &relogio::agora())?;
        matricula = Some(m);
    }

    let motivo_serie = motivo.as_deref().or(Some("ajuste ao novo período do vínculo"));
    for (s, linhas) in novas {
        vigencias::alterar(
            tx,
            Pedido {
                serie: s,
                dono_id: vinculo_id,
                alteracao: Alteracao::Substituir { linhas },
                limite: Limite::Livre,
                motivo: motivo_serie,
                versao_vista: None,
                usuario_id,
                origem: "ui",
            },
        )?;
    }
    if ini_novo != ini_velho && tipo.aceita_cargo_e_escala() && v.tipo.aceita_cargo_e_escala() {
        mover_experiencia(
            tx,
            usuario_id,
            vinculo_id,
            v.datas.inicio,
            ini_velho,
            ini_novo,
            motivo.as_deref(),
        )?;
    }

    let versao = v.versao + 1;
    tx.execute(
        "UPDATE vinculo SET tipo = ?2, inicio = ?3, encerramento = ?4, encerramento_desconhecido = ?5,
                ultima_informacao = ?6, motivo_encerramento = ?7, matricula = ?8, versao = ?9, atualizado_em = ?10
         WHERE id = ?1",
        params![
            vinculo_id,
            tipo.como_str(),
            datas.inicio.map(formatar_data),
            datas.encerramento.map(formatar_data),
            datas.encerramento_desconhecido,
            datas.ultima_informacao.map(formatar_data),
            motivo_enc,
            matricula,
            versao,
            relogio::agora()
        ],
    )?;
    let corpo = |tipo: TipoVinculo, d: &DatasVinculo, mot: &Option<String>, m: Option<i64>| {
        let mut j = datas_json(d);
        j["campo"] = json!("datas");
        j["tipo"] = json!(tipo.como_str());
        j["motivo_encerramento"] = json!(mot);
        j["matricula"] = json!(m);
        j
    };
    let antes = corpo(v.tipo, &v.datas, &v.motivo_encerramento, v.matricula);
    let mut depois = corpo(tipo, &datas, &motivo_enc, matricula);
    depois["evento"] = json!("edicao");
    depois["versao"] = json!(versao);
    depois["apagadas"] = json!(apagar.len());
    auditoria::registrar(
        tx,
        Registro {
            acao: "correcao",
            entidade: "vinculo",
            entidade_id: vinculo_id,
            usuario_id: Some(usuario_id),
            antes: Some(antes),
            depois: Some(depois),
            motivo: motivo.as_deref(),
            origem: "ui",
            ..Default::default()
        },
    )?;
    refazer_dias_derivados(tx, vinculo_id)?;
    Ok(v.pessoa_id)
}

fn recusa_por_uso(o_que: &str, usos: &[(&'static str, i64)]) -> Erro {
    let lista: Vec<String> = usos.iter().map(|(n, q)| format!("{n}: {q}")).collect();
    Erro::ComOferta {
        codigo: "vinculo_em_uso",
        mensagem: format!("não dá para {o_que}: o vínculo já tem uso ({})", lista.join("; ")),
        dados: json!({ "usos": usos.iter().map(|(n, q)| json!({ "nome": n, "quantidade": q })).collect::<Vec<_>>() }),
        conflito: true,
    }
}

// =============================================================================================
// Excluir o vínculo
// =============================================================================================

/// `DELETE /vinculos/{id}`: só vínculo criado por engano, sem nenhum uso. Devolve a pessoa.
pub(super) fn excluir_vinculo(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
) -> Result<String, Erro> {
    let v = carregar_vinculo(tx, vinculo_id)?;
    let total: i64 =
        tx.query_row("SELECT count(*) FROM vinculo WHERE pessoa_id = ?1", [&v.pessoa_id], |r| r.get(0))?;
    if total <= 1 {
        return Err(Erro::ConflitoCodigo {
            codigo: "ultimo_vinculo",
            mensagem: "este é o único vínculo da pessoa; crie o outro antes ou mescle os cadastros".into(),
        });
    }
    let usos = crate::vinculos_lote::usos_do_vinculo(tx, vinculo_id)?;
    if !usos.is_empty() {
        return Err(recusa_por_uso("excluir o vínculo", &usos));
    }
    let cat = carregar_catalogo(tx)?;
    let linhas: Vec<Value> = SERIES
        .iter()
        .flat_map(|s| {
            vigencias::carregar(tx, *s, vinculo_id)
                .unwrap_or_default()
                .into_iter()
                .map(|l| linha_texto(&cat, *s, &l).into())
                .collect::<Vec<Value>>()
        })
        .collect();
    for sql in crate::vinculos_lote::LIMPAR {
        tx.execute(sql, [vinculo_id])?;
    }
    // O número nunca foi usado de verdade: volta a ficar livre.
    tx.execute(
        "INSERT INTO matricula_liberacao (atribuicao_seq, liberada_em)
         SELECT seq, ?2 FROM matricula_em_uso WHERE vinculo_id = ?1",
        params![vinculo_id, relogio::agora()],
    )?;
    tx.execute("DELETE FROM vinculo WHERE id = ?1", [vinculo_id]).map_err(|e| match e {
        rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::ConstraintViolation => {
            Erro::ConflitoCodigo {
                codigo: "vinculo_em_uso",
                mensagem: "o vínculo ainda tem registros ligados a ele".into(),
            }
        }
        e => e.into(),
    })?;
    auditoria::registrar(
        tx,
        Registro {
            acao: "exclusao_logica",
            entidade: "pessoa",
            entidade_id: &v.pessoa_id,
            usuario_id: Some(usuario_id),
            antes: Some(json!({
                "evento": "vinculo_excluido",
                "pessoa_id": v.pessoa_id,
                "vinculo_id": vinculo_id,
                "tipo": v.tipo.como_str(),
                "matricula": v.matricula,
                "datas": datas_json(&v.datas),
                "linhas": linhas,
            })),
            depois: Some(json!({
                "evento": "vinculo_excluido",
                "pessoa_id": v.pessoa_id,
                "vinculo_id": vinculo_id,
                "tipo": v.tipo.como_str(),
                "matricula": v.matricula,
                "datas": datas_json(&v.datas),
                "linhas": linhas,
            })),
            origem: "ui",
            ..Default::default()
        },
    )?;
    Ok(v.pessoa_id)
}

// =============================================================================================
// Linhas das séries
// =============================================================================================

/// Valor de uma linha de série do vínculo. Cada série lê só os campos que lhe cabem.
#[derive(Debug, Clone, Default, Deserialize, Serialize, utoipa::ToSchema)]
pub struct ValorLinha {
    /// Cargo.
    #[serde(default)]
    pub cargo_id: Option<String>,
    /// Cargo: de confiança.
    #[serde(default)]
    pub cargo_confianca: bool,
    /// Escala.
    #[serde(default)]
    pub tipo_escala: Option<TipoEscala>,
    /// Escala 12x36: equipe.
    #[serde(default)]
    pub equipe_id: Option<String>,
    /// Escala: turno.
    #[serde(default)]
    pub turno: Option<Turno>,
    /// Salário individual, em centavos.
    #[serde(default)]
    pub salario_centavos: Option<i64>,
    /// Departamento.
    #[serde(default)]
    pub departamento_id: Option<String>,
    /// Benefícios.
    #[serde(default)]
    pub elegibilidade: Option<Elegibilidade>,
}

fn valor_da_linha(tx: &Transaction<'_>, serie: Serie, v: &ValorLinha) -> Result<Valor, Erro> {
    let vv = match serie {
        Serie::VinculoCargo => ValorVinculo::Cargo(Some((
            v.cargo_id.clone().ok_or_else(|| Erro::Invalido("informe o cargo".into()))?,
            v.cargo_confianca,
        ))),
        Serie::VinculoEscala => ValorVinculo::Escala(Some((
            v.tipo_escala.ok_or_else(|| Erro::Invalido("informe o tipo de escala".into()))?,
            v.equipe_id.clone(),
            v.turno,
        ))),
        Serie::VinculoSalarioExcecao => ValorVinculo::Salario(Some(
            v.salario_centavos.ok_or_else(|| Erro::Invalido("informe o salário".into()))?,
        )),
        Serie::VinculoDepartamento => ValorVinculo::Departamento(Some(
            v.departamento_id.clone().ok_or_else(|| Erro::Invalido("informe o departamento".into()))?,
        )),
        Serie::VinculoElegibilidade => ValorVinculo::Elegibilidade(Some(
            v.elegibilidade.ok_or_else(|| Erro::Invalido("informe os benefícios".into()))?,
        )),
        _ => return Err(Erro::Invalido("o valor só se edita nas séries do vínculo".into())),
    };
    let (_, valor) = serie_e_valor(tx, vv)?;
    valor.ok_or_else(|| Erro::Invalido("informe o valor".into()))
}

/// Uma linha da lista final de uma série.
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct LinhaFinal {
    /// Id da linha que continua; sem id, a linha é nova.
    #[serde(default)]
    pub id: Option<String>,
    /// Primeiro dia (`YYYY-MM-DD`).
    pub inicio: String,
    /// Último dia mais um (exclusivo); `null` = em aberto.
    #[serde(default)]
    pub fim: Option<String>,
    pub valor: ValorLinha,
}

/// A lista final de linhas de uma série do vínculo.
#[derive(Debug, Clone, Deserialize, Serialize, utoipa::ToSchema)]
pub struct SubstituicaoSerie {
    pub linhas: Vec<LinhaFinal>,
    /// Motivo (obrigatório no salário individual quando um valor muda).
    #[serde(default)]
    pub motivo: Option<String>,
    /// Versão da série lida (`versao` do perfil); se mudou, 409 `vigencia_alterada`.
    #[serde(default)]
    pub versao: Option<String>,
}

/// Limite de uma série do vínculo quando só o resultado conta: cobertura se a lista começa na
/// admissão (ou antes) e o tipo exige a série; senão, só caber no vínculo.
fn limite_do_resultado(v: &VinculoBd, serie: Serie, primeiro_inicio: Option<Date>) -> Result<Limite, Erro> {
    if !v.tipo.aceita_cargo_e_escala() {
        return Err(Erro::Invalido(
            "o vínculo externo não tem cargo, escala, salário nem departamento".into(),
        ));
    }
    let inicio = v.datas.inicio.unwrap_or_else(inicio_a_confirmar);
    let fim = v.datas.fim_exclusivo();
    let exige = match serie {
        Serie::VinculoCargo => v.tipo.exige_cargo(),
        Serie::VinculoEscala => v.tipo.exige_escala(),
        _ => false,
    };
    Ok(if exige && primeiro_inicio.is_some_and(|p| p <= inicio) {
        Limite::Cobertura { inicio, fim }
    } else {
        Limite::Dentro { inicio, fim }
    })
}

/// `PUT /vinculos/{id}/{serie}`: a lista final de linhas; só o resultado é validado.
pub(super) fn substituir_serie(
    tx: &Transaction<'_>,
    usuario_id: &str,
    vinculo_id: &str,
    serie: Serie,
    s: &SubstituicaoSerie,
) -> Result<String, Erro> {
    let v = carregar_vinculo(tx, vinculo_id)?;
    let mut linhas: Vec<LinhaSerie> = Vec::with_capacity(s.linhas.len());
    for l in &s.linhas {
        let inicio = data_obrigatoria(&l.inicio, "início da linha")?;
        let fim = data_opcional(l.fim.as_deref(), "fim da linha")?;
        let vigencia = Vigencia::nova(inicio, fim).map_err(vigencias::oferta)?;
        let valor = valor_da_linha(tx, serie, &l.valor)?;
        linhas.push(Linha { id: l.id.clone().filter(|i| !i.trim().is_empty()), vigencia, valor });
    }
    let limite = limite_do_resultado(&v, serie, linhas.iter().map(|l| l.vigencia.inicio).min())?;
    vigencias::alterar(
        tx,
        Pedido {
            serie,
            dono_id: vinculo_id,
            alteracao: Alteracao::Substituir { linhas },
            limite,
            motivo: s.motivo.as_deref(),
            versao_vista: s.versao.as_deref(),
            usuario_id,
            origem: "ui",
        },
    )?;
    Ok(v.pessoa_id)
}

/// O que `PATCH /vigencias/{tabela}/{id}` pode mudar além do início.
#[derive(Debug, Clone, Copy, Default)]
pub struct EdicaoLinha<'a> {
    pub inicio: Option<&'a str>,
    /// Novo fim (exclusivo).
    pub fim: Option<&'a str>,
    /// Deixar a linha em aberto.
    pub aberta: bool,
    pub valor: Option<&'a ValorLinha>,
    pub motivo: Option<&'a str>,
    pub versao_vista: Option<&'a str>,
}

fn dono_da_linha(tx: &Transaction<'_>, serie: Serie, linha_id: &str) -> Result<String, Erro> {
    tx.query_row(&format!("SELECT {} FROM {} WHERE id = ?1", serie.dono(), serie.tabela()), [linha_id], |r| {
        r.get(0)
    })
    .optional()?
    .ok_or(Erro::NaoEncontrado)
}

/// Edita uma linha no lugar: início, fim e valor. Devolve o dono da série.
pub(super) fn editar_linha(
    tx: &Transaction<'_>,
    usuario_id: &str,
    serie: Serie,
    linha_id: &str,
    e: EdicaoLinha<'_>,
) -> Result<String, Erro> {
    let dono = dono_da_linha(tx, serie, linha_id)?;
    let atuais = vigencias::carregar(tx, serie, &dono)?;
    let atual = atuais.iter().find(|l| l.id.as_deref() == Some(linha_id)).ok_or(Erro::NaoEncontrado)?;
    if e.aberta && e.fim.is_some() {
        return Err(Erro::Invalido("informe o fim ou deixe a linha em aberto, não os dois".into()));
    }
    let inicio = match e.inicio {
        Some(i) => data_obrigatoria(i, "início")?,
        None => atual.vigencia.inicio,
    };
    let fim = match (e.fim, e.aberta) {
        (Some(f), _) => Some(data_obrigatoria(f, "fim")?),
        (None, true) => None,
        (None, false) => atual.vigencia.fim,
    };
    let vigencia = Vigencia::nova(inicio, fim).map_err(vigencias::oferta)?;
    let valor = e.valor.map(|v| valor_da_linha(tx, serie, v)).transpose()?;
    let limite = limite_para(tx, serie, &dono, &atuais, linha_id, vigencia)?;
    vigencias::alterar(
        tx,
        Pedido {
            serie,
            dono_id: &dono,
            alteracao: Alteracao::Editar { id: linha_id.to_string(), vigencia, valor },
            limite,
            motivo: e.motivo,
            versao_vista: e.versao_vista,
            usuario_id,
            origem: "ui",
        },
    )?;
    Ok(dono)
}

/// O limite da série depois de editar a linha `linha_id` para `vigencia`.
fn limite_para(
    tx: &Transaction<'_>,
    serie: Serie,
    dono: &str,
    atuais: &[LinhaSerie],
    linha_id: &str,
    vigencia: Vigencia,
) -> Result<Limite, Erro> {
    match serie {
        Serie::VinculoCargo
        | Serie::VinculoEscala
        | Serie::VinculoSalarioExcecao
        | Serie::VinculoDepartamento
        | Serie::VinculoElegibilidade => {
            let v = carregar_vinculo(tx, dono)?;
            let primeiro = atuais
                .iter()
                .map(|l| if l.id.as_deref() == Some(linha_id) { vigencia.inicio } else { l.vigencia.inicio })
                .min();
            limite_do_resultado(&v, serie, primeiro)
        }
        Serie::CargoSalario | Serie::EquipeAncora | Serie::EquipeLider => Ok(Limite::Livre),
    }
}

/// Exclui uma linha escolhendo o que fazer com o espaço. Devolve o dono da série.
pub(super) fn excluir_linha(
    tx: &Transaction<'_>,
    usuario_id: &str,
    serie: Serie,
    linha_id: &str,
    lacuna: Lacuna,
    motivo: Option<&str>,
    versao_vista: Option<&str>,
) -> Result<String, Erro> {
    let dono = dono_da_linha(tx, serie, linha_id)?;
    let atuais = vigencias::carregar(tx, serie, &dono)?;
    let restantes_primeiro =
        atuais.iter().filter(|l| l.id.as_deref() != Some(linha_id)).map(|l| l.vigencia.inicio).min();
    let limite = match serie {
        Serie::VinculoCargo
        | Serie::VinculoEscala
        | Serie::VinculoSalarioExcecao
        | Serie::VinculoDepartamento
        | Serie::VinculoElegibilidade => {
            let v = carregar_vinculo(tx, &dono)?;
            // Excluir a primeira linha sem repor o começo deixa a série sem cobertura: a oferta
            // de ajuste (`serie_sem_valor`) diz como seguir.
            let cobertura = limite_do_resultado(&v, serie, atuais.iter().map(|l| l.vigencia.inicio).min())?;
            match (cobertura, restantes_primeiro) {
                (Limite::Cobertura { .. }, _) => cobertura,
                (outro, _) => outro,
            }
        }
        Serie::CargoSalario | Serie::EquipeAncora | Serie::EquipeLider => Limite::Livre,
    };
    vigencias::alterar(
        tx,
        Pedido {
            serie,
            dono_id: &dono,
            alteracao: Alteracao::Excluir { id: linha_id.to_string(), lacuna },
            limite,
            motivo,
            versao_vista,
            usuario_id,
            origem: "ui",
        },
    )?;
    Ok(dono)
}
