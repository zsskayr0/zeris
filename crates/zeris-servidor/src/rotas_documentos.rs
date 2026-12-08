//! Rotas da fatia 3 de documentos: "a classificar", sugestões, classificação, atestado,
//! acervo, descarte, duplicatas, páginas e palavras-chave.
//!
//! Acesso (D13): a Consulta só envia (`POST /arquivos` e `POST /documentos/a-classificar`);
//! listar, abrir e classificar é da Direção e do Administrativo; descartar com motivo e editar
//! palavras-chave, só da Direção.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use rusqlite::Transaction;
use serde::Deserialize;

use crate::acervo::{self, Acervo, FiltroAcervo};
use crate::atestado::{self, AtestadoCriado, NovoAtestado};
use crate::auth::UsuarioSessao;
use crate::blobs::{self, BlobGravado};
use crate::documentos::{self, DocumentoVista, NovoArquivo, VersaoLida};
use crate::erro::{CorpoErro, Erro};
use crate::ficha::IdCriado;
use crate::http::{Autenticado, Estado};
use crate::idempotencia;
use crate::paginas::{self, Derivacao};
use crate::pessoas::Visibilidade;
use crate::relogio;
use crate::rotas_ficha::{PedidoArquivo, responder_arquivo};
use crate::rotas_pessoas::{chave_idempotencia, corpo_json, de_json, exigir_direcao, exigir_edicao};
use crate::triagem::{
    self, AplicarSelecionados, Classificacao, Classificado, CriadoAClassificar, FilaAClassificar,
    NovaPalavraChave, NovoAClassificar, PalavraChave, PedidoDescarte, ResultadoItem, Sugestoes,
};

/// Antes da transação: confere que todo arquivo está no armazém e, com várias fotos, gera o
/// PDF derivado e o grava (blob novo, ainda sem linha no banco). Assim nenhum metadado aponta
/// para arquivo ausente: se algo falha aqui, nada foi escrito no banco.
pub(crate) async fn preparar_paginas(
    estado: &Estado,
    arquivos: Vec<NovoArquivo>,
) -> Result<Option<BlobGravado>, Erro> {
    if arquivos.len() > documentos::MAX_PAGINAS {
        return Err(Erro::Invalido(format!("no máximo {} páginas por documento", documentos::MAX_PAGINAS)));
    }
    let armazem = estado.blobs.clone();
    tokio::task::spawn_blocking(move || {
        let ausente = || Erro::ConflitoCodigo {
            codigo: "arquivo_nao_enviado",
            mensagem: "o arquivo não está no servidor; envie de novo".into(),
        };
        for a in &arquivos {
            if !armazem.existe(&a.sha256) {
                return Err(ausente());
            }
        }
        if arquivos.len() < 2 {
            return Ok(None);
        }
        let mut bytes = Vec::with_capacity(arquivos.len());
        for a in &arquivos {
            let caminho = armazem.caminho(&a.sha256).map_err(|_| ausente())?;
            bytes.push(std::fs::read(caminho).map_err(|_| ausente())?);
        }
        let mimes: Vec<&str> = bytes.iter().map(|b| blobs::detectar_mime(b).unwrap_or("")).collect();
        paginas::conferir_paginas(&mimes)?;
        match paginas::gerar_pdf(&bytes)? {
            Derivacao::Gerado(pdf) => armazem
                .gravar(pdf.as_slice())
                .map(Some)
                .map_err(|e| Erro::interno(format!("falha ao guardar o PDF derivado: {e}"))),
            Derivacao::SemDecodificador => Ok(None),
        }
    })
    .await
    .map_err(|e| Erro::interno(format!("tarefa de páginas falhou: {e}")))?
}

/// Criação idempotente que devolve outro corpo que não `IdCriado`.
async fn uma_vez<T>(
    estado: Estado,
    usuario: UsuarioSessao,
    cabecalhos: &HeaderMap,
    rota: &'static str,
    corpo: serde_json::Value,
    f: impl FnOnce(&Transaction<'_>, &UsuarioSessao) -> Result<T, Erro> + Send + 'static,
) -> Result<(StatusCode, Json<T>), Erro>
where
    T: serde::Serialize + for<'de> Deserialize<'de> + Send + 'static,
{
    let chave = chave_idempotencia(cabecalhos)?;
    let v = estado
        .banco
        .escrever(move |tx| {
            idempotencia::uma_vez(tx, &usuario.id, &chave, rota, &corpo, |tx| corpo_json(&f(tx, &usuario)?))
        })
        .await?;
    Ok((StatusCode::CREATED, Json(de_json(v)?)))
}

/// Escreve no documento e devolve o documento atualizado (Edição).
async fn escrever(
    estado: Estado,
    usuario: UsuarioSessao,
    id: String,
    f: impl FnOnce(&Transaction<'_>, &str, Visibilidade, &str) -> Result<(), Erro> + Send + 'static,
) -> Result<Json<DocumentoVista>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                f(tx, &usuario.id, vis, &id)?;
                documentos::um(tx, vis, &id, relogio::hoje())
            })
            .await?,
    ))
}

// ---------- a classificar ----------

#[utoipa::path(post, path = "/api/v1/documentos/a-classificar", tag = "documentos",
    security(("sessao" = [])),
    params(("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = NovoAClassificar,
    responses(
        (status = 201, description = "Na fila \"a classificar\", sem pessoa nem categoria. Todos os papéis", body = CriadoAClassificar),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 409, description = "`arquivo_nao_enviado`", body = CorpoErro),
        (status = 422, description = "`pagina_nao_imagem` ou dados inválidos", body = CorpoErro),
    ))]
pub async fn enviar_a_classificar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    cabecalhos: HeaderMap,
    Json(n): Json<NovoAClassificar>,
) -> Result<(StatusCode, Json<CriadoAClassificar>), Erro> {
    let derivado = preparar_paginas(&estado, n.arquivos()).await?;
    let corpo = corpo_json(&n)?;
    uma_vez(estado, usuario, &cabecalhos, "POST /api/v1/documentos/a-classificar", corpo, move |tx, u| {
        triagem::criar(tx, &u.id, Visibilidade::de(u.papel), &n, derivado.as_ref())
    })
    .await
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct FiltroFila {
    /// Só um grupo (o texto de `grupos[].grupo`).
    pub grupo: Option<String>,
    /// `proximo_cursor` da página anterior.
    pub cursor: Option<String>,
    /// Padrão 50, máximo 200.
    pub limite: Option<u32>,
}

#[utoipa::path(get, path = "/api/v1/documentos/a-classificar", tag = "documentos",
    security(("sessao" = [])),
    params(FiltroFila),
    responses(
        (status = 200, description = "A fila, do mais antigo para o mais novo, com o total por grupo", body = FilaAClassificar),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
    ))]
pub async fn fila_a_classificar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Query(f): Query<FiltroFila>,
) -> Result<Json<FilaAClassificar>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(
        estado
            .banco
            .ler(move |c| {
                triagem::fila(c, vis, f.grupo.as_deref(), f.cursor.as_deref(), f.limite, relogio::hoje())
            })
            .await?,
    ))
}

#[utoipa::path(post, path = "/api/v1/documentos/a-classificar/aplicar", tag = "documentos",
    security(("sessao" = [])),
    request_body = AplicarSelecionados,
    responses(
        (status = 200, description = "Resultado por documento; um item inválido não desfaz os outros", body = [ResultadoItem]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 422, description = "Sem pessoa nem categoria, pessoa ou categoria inválida, ou seleção vazia", body = CorpoErro),
    ))]
pub async fn aplicar_selecionados(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(a): Json<AplicarSelecionados>,
) -> Result<Json<Vec<ResultadoItem>>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(estado.banco.escrever(move |tx| triagem::aplicar(tx, &usuario.id, vis, &a)).await?))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct PedidoSugestoes {
    /// Pessoa já escolhida (para sugerir as ocorrências dela).
    pub pessoa_id: Option<String>,
}

#[utoipa::path(get, path = "/api/v1/documentos/{id}/sugestoes", tag = "documentos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do documento"), PedidoSugestoes),
    responses(
        (status = 200, description = "Sugestões sem IA: pessoa, categoria, data e ocorrência", body = Sugestoes),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Documento inexistente", body = CorpoErro),
    ))]
pub async fn sugestoes(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Query(p): Query<PedidoSugestoes>,
) -> Result<Json<Sugestoes>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(
        estado
            .banco
            .ler(move |c| triagem::sugestoes(c, vis, &id, p.pessoa_id.as_deref(), relogio::hoje()))
            .await?,
    ))
}

#[utoipa::path(post, path = "/api/v1/documentos/{id}/classificar", tag = "documentos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do documento")),
    request_body = Classificacao,
    responses(
        (status = 200, description = "Classificado (ativo), com a ligação pedida", body = Classificado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Documento inexistente", body = CorpoErro),
        (status = 409, description = "`registro_alterado` ou `nao_esta_a_classificar`", body = CorpoErro),
        (status = 422, description = "`sem_vinculo_ativo` ou dados inválidos", body = CorpoErro),
    ))]
pub async fn classificar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(c): Json<Classificacao>,
) -> Result<Json<Classificado>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                let ocorrencia_criada = triagem::classificar(tx, &usuario.id, vis, &id, &c)?;
                Ok(Classificado {
                    documento: documentos::um(tx, vis, &id, relogio::hoje())?,
                    ocorrencia_criada,
                })
            })
            .await?,
    ))
}

#[utoipa::path(post, path = "/api/v1/documentos/{id}/fora-de-escopo", tag = "documentos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do documento")),
    request_body = VersaoLida,
    responses(
        (status = 200, description = "Fora de escopo (sai da fila; o arquivo fica guardado)", body = DocumentoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Documento inexistente", body = CorpoErro),
        (status = 409, description = "`registro_alterado` ou `nao_esta_a_classificar`", body = CorpoErro),
    ))]
pub async fn fora_de_escopo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(v): Json<VersaoLida>,
) -> Result<Json<DocumentoVista>, Erro> {
    escrever(estado, usuario, id, move |tx, u, vis, id| triagem::fora_de_escopo(tx, u, vis, id, v.versao))
        .await
}

#[utoipa::path(post, path = "/api/v1/documentos/{id}/descartar", tag = "documentos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do documento")),
    request_body = PedidoDescarte,
    responses(
        (status = 200, description = "Descartado com motivo (o arquivo fica guardado)", body = DocumentoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Documento inexistente", body = CorpoErro),
        (status = 409, description = "`registro_alterado` ou `documento_descartado`", body = CorpoErro),
        (status = 422, description = "Sem motivo", body = CorpoErro),
    ))]
pub async fn descartar(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(p): Json<PedidoDescarte>,
) -> Result<Json<DocumentoVista>, Erro> {
    exigir_direcao(&usuario)?;
    escrever(estado, usuario, id, move |tx, u, vis, id| triagem::descartar(tx, u, vis, id, &p)).await
}

#[utoipa::path(post, path = "/api/v1/documentos/{id}/descartar-duplicata", tag = "documentos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do documento")),
    request_body = VersaoLida,
    responses(
        (status = 200, description = "\"Descartar este\": o conteúdo continua no outro documento", body = DocumentoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Documento inexistente", body = CorpoErro),
        (status = 409, description = "`registro_alterado` ou `nao_e_duplicata`", body = CorpoErro),
    ))]
pub async fn descartar_duplicata(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(v): Json<VersaoLida>,
) -> Result<Json<DocumentoVista>, Erro> {
    escrever(estado, usuario, id, move |tx, u, vis, id| {
        triagem::descartar_duplicata(tx, u, vis, id, v.versao)
    })
    .await
}

#[utoipa::path(post, path = "/api/v1/documentos/{id}/manter-duplicata", tag = "documentos",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id do documento")),
    request_body = VersaoLida,
    responses(
        (status = 200, description = "\"Manter mesmo assim\": deixa de apontar a duplicata", body = DocumentoVista),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Documento inexistente", body = CorpoErro),
        (status = 409, description = "`registro_alterado` ou `nao_e_duplicata`", body = CorpoErro),
    ))]
pub async fn manter_duplicata(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(v): Json<VersaoLida>,
) -> Result<Json<DocumentoVista>, Erro> {
    escrever(estado, usuario, id, move |tx, u, vis, id| triagem::manter_duplicata(tx, u, vis, id, v.versao))
        .await
}

// ---------- atestado ----------

#[utoipa::path(post, path = "/api/v1/atestados", tag = "documentos",
    security(("sessao" = [])),
    params(("Idempotency-Key" = String, Header, description = "Chave única por tentativa")),
    request_body = NovoAtestado,
    responses(
        (status = 201, description = "Ocorrência, documento e ligação numa transação; diz quantos plantões o período afeta (sem efeito em VA, VT ou folha nesta fatia)", body = AtestadoCriado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 409, description = "`arquivo_nao_enviado` ou `chave_reutilizada`", body = CorpoErro),
        (status = 422, description = "`sem_vinculo_ativo`, `pagina_nao_imagem` ou dados inválidos", body = CorpoErro),
    ))]
pub async fn criar_atestado(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    cabecalhos: HeaderMap,
    Json(n): Json<NovoAtestado>,
) -> Result<(StatusCode, Json<AtestadoCriado>), Erro> {
    exigir_edicao(&usuario)?;
    let derivado = preparar_paginas(&estado, n.arquivos.clone()).await?;
    let corpo = corpo_json(&n)?;
    uma_vez(estado, usuario, &cabecalhos, "POST /api/v1/atestados", corpo, move |tx, u| {
        atestado::criar(tx, &u.id, Visibilidade::de(u.papel), &n, derivado.as_ref())
    })
    .await
}

// ---------- acervo e páginas ----------

#[utoipa::path(get, path = "/api/v1/documentos", tag = "documentos",
    security(("sessao" = [])),
    params(FiltroAcervo),
    responses(
        (status = 200, description = "Acervo filtrado, em ordem Pessoa › Categoria", body = Acervo),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 422, description = "Filtro inválido", body = CorpoErro),
    ))]
pub async fn acervo(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Query(f): Query<FiltroAcervo>,
) -> Result<Json<Acervo>, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    Ok(Json(estado.banco.ler(move |c| acervo::listar(c, vis, &f, relogio::hoje())).await?))
}

#[utoipa::path(get, path = "/api/v1/documentos/{id}/paginas/{n}/arquivo", tag = "documentos",
    security(("sessao" = [])),
    params(
        ("id" = String, Path, description = "Id do documento"),
        ("n" = i64, Path, description = "Número da página (1, 2…) da versão mais nova"),
        ("baixar" = Option<bool>, Query, description = "`true` = download; senão, abre no navegador"),
    ),
    responses(
        (status = 200, description = "A foto original. Classe diferente de `geral` grava o acesso", content_type = "application/octet-stream", body = Vec<u8>),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
        (status = 404, description = "Documento ou página inexistente", body = CorpoErro),
    ))]
pub async fn abrir_pagina(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path((id, n)): Path<(String, i64)>,
    Query(p): Query<PedidoArquivo>,
) -> Result<Response, Erro> {
    exigir_edicao(&usuario)?;
    let vis = Visibilidade::de(usuario.papel);
    let baixar = p.baixar;
    let a = estado
        .banco
        .escrever(move |tx| documentos::abrir_pagina(tx, &usuario.id, vis, &id, n, baixar))
        .await?;
    responder_arquivo(&estado, a, baixar).await
}

// ---------- palavras-chave ----------

#[utoipa::path(get, path = "/api/v1/documento-palavras", tag = "cadastros",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Palavras-chave que sugerem a categoria", body = [PalavraChave]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção e Administrativo", body = CorpoErro),
    ))]
pub async fn listar_palavras(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
) -> Result<Json<Vec<PalavraChave>>, Erro> {
    exigir_edicao(&usuario)?;
    Ok(Json(estado.banco.ler(triagem::listar_palavras).await?))
}

#[utoipa::path(post, path = "/api/v1/documento-palavras", tag = "cadastros",
    security(("sessao" = [])),
    request_body = NovaPalavraChave,
    responses(
        (status = 201, description = "Criada", body = IdCriado),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 409, description = "`palavra_existente`", body = CorpoErro),
        (status = 422, description = "Palavra ou categoria inválida", body = CorpoErro),
    ))]
pub async fn criar_palavra(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Json(n): Json<NovaPalavraChave>,
) -> Result<(StatusCode, Json<IdCriado>), Erro> {
    exigir_direcao(&usuario)?;
    let id = estado.banco.escrever(move |tx| triagem::criar_palavra(tx, &usuario.id, &n)).await?;
    Ok((StatusCode::CREATED, Json(IdCriado { id })))
}

#[utoipa::path(patch, path = "/api/v1/documento-palavras/{id}", tag = "cadastros",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da palavra-chave")),
    request_body = NovaPalavraChave,
    responses(
        (status = 200, description = "Alterada", body = [PalavraChave]),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Inexistente", body = CorpoErro),
        (status = 409, description = "`palavra_existente`", body = CorpoErro),
        (status = 422, description = "Palavra ou categoria inválida", body = CorpoErro),
    ))]
pub async fn alterar_palavra(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
    Json(n): Json<NovaPalavraChave>,
) -> Result<Json<Vec<PalavraChave>>, Erro> {
    exigir_direcao(&usuario)?;
    Ok(Json(
        estado
            .banco
            .escrever(move |tx| {
                triagem::alterar_palavra(tx, &usuario.id, &id, &n)?;
                triagem::listar_palavras(tx)
            })
            .await?,
    ))
}

#[utoipa::path(delete, path = "/api/v1/documento-palavras/{id}", tag = "cadastros",
    security(("sessao" = [])),
    params(("id" = String, Path, description = "Id da palavra-chave")),
    responses(
        (status = 204, description = "Excluída"),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Só Direção", body = CorpoErro),
        (status = 404, description = "Inexistente", body = CorpoErro),
    ))]
pub async fn excluir_palavra(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
    Path(id): Path<String>,
) -> Result<StatusCode, Erro> {
    exigir_direcao(&usuario)?;
    estado.banco.escrever(move |tx| triagem::excluir_palavra(tx, &usuario.id, &id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
