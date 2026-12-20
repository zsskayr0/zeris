//! Rotas HTTP, extratores de sessão e camadas de segurança.
//!
//! A API fica em `/api/v1` e o contrato é gerado destas anotações (`crate::api`). A SPA é servida
//! na mesma origem, a partir de `Config::dir_web`.

use std::io::Write as _;
use std::time::Instant;

use axum::body::Body;
use axum::extract::MatchedPath;
use flate2::Compression;
use flate2::write::GzEncoder;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, FromRequestParts, Request, State};
use axum::http::header::{self, HeaderMap, HeaderValue};
use axum::http::request::Parts;
use axum::http::{Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, delete, get, patch, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use tower_http::services::{ServeDir, ServeFile};

use crate::auth::{self, Limitador, TrocaSenha, UsuarioSessao};
use crate::blobs::ArmazemBlobs;
use crate::config::Config;
use crate::db::Banco;
use crate::erro::{CorpoErro, Erro};
use crate::foto;
use crate::relogio;
use crate::rotas_contas as contas;
use crate::rotas_documentos as docs;
use crate::rotas_documentos_massa as massa;
use crate::rotas_escala as escala;
use crate::rotas_ficha as ficha;
use crate::rotas_folha;
use crate::rotas_pessoas as pessoas;
use crate::sistema::{self, EstadoSistema, Protecao};

pub const COOKIE_SESSAO: &str = "zeris_sessao";

/// Política de conteúdo da SPA: nada de script, estilo ou conexão fora da própria origem.
const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; \
font-src 'self'; connect-src 'self'; object-src 'none'; base-uri 'none'; form-action 'self'; \
frame-ancestors 'none'";

/// Página de prévia de documentos (`/previa.html`), aberta só em `<iframe sandbox>` pela própria
/// SPA: recebe os bytes por `postMessage`, sem rede nem origem (o `sandbox` da CSP isola mesmo
/// se aberta direto). O estilo inline é do docx-preview.
const CSP_PREVIA: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src blob: data:; font-src data: blob:; connect-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'self'; sandbox allow-scripts";

#[derive(Clone)]
pub struct Estado {
    pub banco: Banco,
    pub blobs: ArmazemBlobs,
    pub config: Arc<Config>,
    pub limitador: Arc<Limitador>,
    /// Tentativas com links de convite e de redefinição, contadas por token (hash).
    pub limitador_links: Arc<Limitador>,
    /// Uma imagem processada por vez, para vários envios juntos não esgotarem a memória.
    pub vez_da_imagem: Arc<Semaphore>,
    pub iniciado_em: Arc<str>,
    /// Busca de endereço pelo CEP (ViaCEP); os testes trocam o cliente por um falso.
    pub cep: Arc<crate::cep::ServicoCep>,
}

impl Estado {
    pub fn novo(banco: Banco, blobs: ArmazemBlobs, config: Config) -> Self {
        Self {
            banco,
            blobs,
            config: Arc::new(config),
            limitador: Arc::new(Limitador::novo(5, Duration::from_secs(15 * 60))),
            limitador_links: Arc::new(Limitador::novo(5, Duration::from_secs(15 * 60))),
            vez_da_imagem: Arc::new(Semaphore::new(1)),
            iniciado_em: relogio::agora().into(),
            cep: Arc::new(crate::cep::ServicoCep::default()),
        }
    }
}

pub fn rotas(estado: Estado) -> Router {
    let mut app = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/health/ready", get(pronto))
        .route("/api/v1/sessao", post(entrar).delete(sair))
        .route("/api/v1/eu", get(eu))
        .route("/api/v1/eu/senha", post(trocar_senha))
        .route("/api/v1/eu/sessoes", get(contas::minhas_sessoes))
        .route(
            "/api/v1/eu/preferencias",
            get(contas::minhas_preferencias).patch(contas::alterar_minhas_preferencias),
        )
        .route("/api/v1/eu/sessoes/{id}", delete(contas::encerrar_minha_sessao))
        .route(
            "/api/v1/eu/foto",
            put(contas::enviar_minha_foto)
                .delete(contas::remover_minha_foto)
                .layer(DefaultBodyLimit::max(foto::LIMITE_ENTRADA_BYTES)),
        )
        .route("/api/v1/usuarios/{id}/foto", get(contas::ver_foto))
        .route("/api/v1/pessoas", get(pessoas::listar).post(pessoas::criar))
        .route("/api/v1/pessoas/readmissao/busca", post(pessoas::buscar_readmissao))
        .route("/api/v1/pessoas/exportar", get(crate::rotas_lote::exportar))
        .route("/api/v1/pessoas/mesclar", post(crate::rotas_lote::mesclar))
        .route("/api/v1/pessoas/mesclar/previa", post(crate::rotas_lote::previa_mescla))
        .route("/api/v1/lotes", post(crate::rotas_lote::aplicar_lote))
        .route("/api/v1/lotes/previa", post(crate::rotas_lote::previa_lote))
        .route("/api/v1/lotes/{id}/desfazer", post(crate::rotas_lote::desfazer_lote))
        .route("/api/v1/pessoas/{id}", get(pessoas::perfil).patch(pessoas::alterar_campo))
        .route("/api/v1/pessoas/{id}/revelar", post(pessoas::revelar))
        .route("/api/v1/pessoas/{id}/readmitir", post(pessoas::readmitir))
        .route("/api/v1/vinculos/{id}/matricula", patch(ficha::corrigir_matricula))
        .route("/api/v1/pessoas/{id}/contatos-emergencia", post(ficha::criar_contato))
        .route(
            "/api/v1/contatos-emergencia/{id}",
            patch(ficha::alterar_contato).delete(ficha::excluir_contato),
        )
        .route("/api/v1/pessoas/{id}/dependentes", post(ficha::criar_dependente))
        .route("/api/v1/dependentes/{id}", patch(ficha::alterar_dependente).delete(ficha::excluir_dependente))
        .route("/api/v1/pessoas/{id}/documentos", get(ficha::listar_documentos).post(ficha::criar_documento))
        .route("/api/v1/listas", get(ficha::listas))
        .route("/api/v1/matriculas/sugestao", get(ficha::sugerir_matricula))
        .route("/api/v1/vinculos/{id}", patch(ficha::alterar_campo_vinculo).delete(pessoas::excluir_vinculo))
        .route(
            "/api/v1/vinculos/{id}/departamento",
            post(pessoas::alterar_departamento_vinculo).put(pessoas::substituir_departamentos),
        )
        .route(
            "/api/v1/vinculos/{id}/elegibilidade",
            post(pessoas::alterar_elegibilidade_vinculo).put(pessoas::substituir_elegibilidades),
        )
        .route(
            "/api/v1/vinculos/{id}/experiencia",
            put(ficha::definir_experiencia).delete(ficha::excluir_experiencia),
        )
        .route("/api/v1/vinculos/{id}/experiencia/prorrogacoes", post(ficha::prorrogar))
        .route("/api/v1/prorrogacoes/{id}", delete(ficha::excluir_prorrogacao))
        .route("/api/v1/vinculos/{id}/beneficios", post(ficha::criar_beneficio))
        .route("/api/v1/beneficios/{id}", patch(ficha::alterar_beneficio).delete(ficha::excluir_beneficio))
        .route("/api/v1/vinculos/{id}/adicionais", post(ficha::criar_adicional))
        .route("/api/v1/adicionais/{id}", patch(ficha::alterar_adicional).delete(ficha::excluir_adicional))
        .route("/api/v1/vinculos/{id}/ocorrencias", post(ficha::criar_ocorrencia))
        .route(
            "/api/v1/ocorrencias",
            get(crate::rotas_ocorrencias::listar).post(crate::rotas_ocorrencias::criar),
        )
        .route("/api/v1/ocorrencias/previa", post(crate::rotas_ocorrencias::previa))
        .route("/api/v1/ocorrencias/sugestoes", get(crate::rotas_ocorrencias::sugestoes))
        .route("/api/v1/ocorrencias/colar", post(crate::rotas_ocorrencias::gravar_colagem))
        .route("/api/v1/ocorrencias/colar/previa", post(crate::rotas_ocorrencias::previa_colagem))
        .route("/api/v1/ocorrencias/exportar", get(crate::rotas_ocorrencias::exportar))
        .route("/api/v1/ocorrencias/atestados/anexos", get(crate::rotas_ocorrencias::zip_atestados))
        .route(
            "/api/v1/ocorrencias/{id}",
            get(crate::rotas_ocorrencias::uma)
                .put(crate::rotas_ocorrencias::editar)
                .patch(ficha::alterar_ocorrencia)
                .delete(ficha::excluir_ocorrencia),
        )
        .route("/api/v1/ocorrencias/{id}/excluir", post(crate::rotas_ocorrencias::excluir))
        .route("/api/v1/ocorrencias/{id}/desfazer", post(crate::rotas_ocorrencias::desfazer))
        .route("/api/v1/ocorrencias/{id}/anexos", post(crate::rotas_ocorrencias::anexar))
        .route(
            "/api/v1/fornecedores",
            get(crate::rotas_ocorrencias::listar_fornecedores)
                .post(crate::rotas_ocorrencias::criar_fornecedor),
        )
        .route("/api/v1/fornecedores/{id}", patch(crate::rotas_ocorrencias::alterar_fornecedor))
        .route("/api/v1/parametros", get(crate::rotas_ocorrencias::listar_parametros))
        .route("/api/v1/parametros/{chave}", put(crate::rotas_ocorrencias::alterar_parametro))
        .route("/api/v1/parametros/{chave}/impacto", get(crate::rotas_ocorrencias::impacto_parametro))
        .route("/api/v1/lancamentos", post(crate::rotas_livro::lancar))
        .route("/api/v1/lancamentos/{id}/estorno", post(crate::rotas_livro::estornar))
        .route("/api/v1/extras", get(crate::rotas_livro::listar_extras))
        .route("/api/v1/extras/quitacoes", post(crate::rotas_livro::quitar_extras))
        .route("/api/v1/pessoas/{id}/extrato", get(crate::rotas_livro::extrato))
        .route("/api/v1/pessoas/{id}/extrato/exportar", get(crate::rotas_livro::exportar_extrato))
        .route("/api/v1/apuracoes/{competencia}", get(crate::rotas_apuracao::ver_apuracao))
        .route("/api/v1/apuracoes/{competencia}/calcular", post(crate::rotas_apuracao::calcular_apuracao))
        .route("/api/v1/apuracoes/{competencia}/exportar", get(crate::rotas_apuracao::exportar_apuracao))
        .route("/api/v1/apuracoes/itens/{id}/ajuste", post(crate::rotas_apuracao::ajustar_item_apuracao))
        .route("/api/v1/pessoas/{id}/previsto", get(crate::rotas_apuracao::previsto_da_pessoa))
        .route("/api/v1/fechamentos/{competencia}", get(crate::rotas_fechamento::ver_fechamento))
        .route("/api/v1/fechamentos/{competencia}/aprovar", post(crate::rotas_fechamento::aprovar_fechamento))
        .route(
            "/api/v1/fechamentos/{competencia}/ciente",
            post(crate::rotas_fechamento::ciente_pendencia_fechamento),
        )
        .route(
            "/api/v1/fechamentos/{competencia}/enviado",
            post(crate::rotas_fechamento::marcar_fechamento_enviado),
        )
        .route(
            "/api/v1/fechamentos/{competencia}/deriva",
            get(crate::rotas_fechamento::ver_deriva_fechamento),
        )
        .route(
            "/api/v1/fechamentos/{competencia}/retificar",
            post(crate::rotas_fechamento::retificar_fechamento),
        )
        .route(
            "/api/v1/fechamentos/{competencia}/levar",
            post(crate::rotas_fechamento::levar_deriva_fechamento),
        )
        .route(
            "/api/v1/fechamentos/{competencia}/versoes/{versao}",
            get(crate::rotas_fechamento::ver_versao_fechamento),
        )
        .route("/api/v1/compensacoes", get(crate::rotas_fechamento::listar_compensacoes))
        .route("/api/v1/compensacoes/{id}/lancar", post(crate::rotas_fechamento::lancar_compensacao))
        .route("/api/v1/compensacoes/{id}/dispensar", post(crate::rotas_fechamento::dispensar_compensacao))
        .route("/api/v1/paralelo/{competencia}", get(crate::rotas_paralelo::paralelo_da_competencia))
        .route(
            "/api/v1/paralelo/{competencia}/arquivo",
            post(crate::rotas_paralelo::enviar_paralelo).layer(DefaultBodyLimit::max(
                usize::try_from(estado.config.limite_upload_bytes).unwrap_or(usize::MAX),
            )),
        )
        .route("/api/v1/paralelo/{competencia}/colunas", put(crate::rotas_paralelo::mapear_coluna_paralelo))
        .route("/api/v1/paralelo/{competencia}/casamentos", put(crate::rotas_paralelo::casar_nome_paralelo))
        .route(
            "/api/v1/paralelo/{competencia}/classificacoes",
            put(crate::rotas_paralelo::classificar_paralelo),
        )
        .route("/api/v1/paralelo/{competencia}/diferencas.csv", get(crate::rotas_paralelo::csv_paralelo))
        .route(
            "/api/v1/importacoes/ocorrencias",
            post(crate::rotas_importacao::enviar).layer(DefaultBodyLimit::max(
                usize::try_from(estado.config.limite_upload_bytes).unwrap_or(usize::MAX),
            )),
        )
        .route("/api/v1/importacoes/ocorrencias/modelo.xlsx", get(crate::rotas_importacao::modelo_xlsx))
        .route("/api/v1/importacoes/ocorrencias/modelo.csv", get(crate::rotas_importacao::modelo_csv))
        .route("/api/v1/importacoes", get(crate::rotas_importacao::listar))
        .route("/api/v1/importacoes/{id}", get(crate::rotas_importacao::uma))
        .route("/api/v1/importacoes/{id}/decisoes", put(crate::rotas_importacao::decidir))
        .route("/api/v1/importacoes/{id}/aplicar", post(crate::rotas_importacao::aplicar))
        .route("/api/v1/importacoes/{id}/cancelar", post(crate::rotas_importacao::cancelar))
        .route("/api/v1/importacoes/{id}/relatorio.csv", get(crate::rotas_importacao::relatorio))
        .route(
            "/api/v1/ocorrencia-tipos",
            get(ficha::listar_tipos_ocorrencia).post(ficha::criar_tipo_ocorrencia),
        )
        .route("/api/v1/ocorrencia-tipos/{id}", patch(ficha::alterar_tipo_ocorrencia))
        .route("/api/v1/departamentos", get(ficha::listar_departamentos).post(ficha::criar_departamento))
        .route("/api/v1/departamentos/{id}", patch(ficha::alterar_departamento))
        .route("/api/v1/municipios", get(ficha::buscar_municipios))
        .route("/api/v1/cep/{cep}", get(ficha::buscar_cep))
        .route("/api/v1/sindicatos", get(ficha::listar_sindicatos).post(ficha::criar_sindicato))
        .route("/api/v1/sindicatos/{id}", patch(ficha::alterar_sindicato))
        .route("/api/v1/documento-categorias", get(ficha::listar_categorias).post(ficha::criar_categoria))
        .route("/api/v1/documento-categorias/{id}", patch(ficha::alterar_categoria))
        .route(
            "/api/v1/arquivos",
            post(ficha::enviar_arquivo).layer(DefaultBodyLimit::max(
                usize::try_from(estado.config.limite_upload_bytes).unwrap_or(usize::MAX),
            )),
        )
        .route("/api/v1/documentos", get(docs::acervo))
        .route(
            "/api/v1/documentos/a-classificar",
            get(docs::fila_a_classificar).post(docs::enviar_a_classificar),
        )
        .route("/api/v1/documentos/a-classificar/aplicar", post(docs::aplicar_selecionados))
        .route("/api/v1/documentos/a-classificar/sugestoes-da-pasta", get(massa::sugestoes_da_pasta))
        .route("/api/v1/documentos/a-classificar/aceitar-sugestoes", post(massa::aceitar_sugestoes))
        .route("/api/v1/documentos/lotes/{id}/desfazer", post(massa::desfazer_lote_documentos))
        .route("/api/v1/documentos/importacoes", get(massa::listar_importacoes_documentos))
        .route("/api/v1/documentos/cruzamento", get(massa::cruzamento_de_atestados))
        .route(
            "/api/v1/folha-rubricas",
            get(rotas_folha::rubricas_folha).put(rotas_folha::alterar_rubricas_folha),
        )
        .route(
            "/api/v1/concessoes",
            get(crate::rotas_concessoes::listar_concessoes).post(crate::rotas_concessoes::conceder),
        )
        .route("/api/v1/concessoes/{id}/revogar", post(crate::rotas_concessoes::revogar_concessao))
        .route("/api/v1/folha/{competencia}", get(rotas_folha::folha_do_mes))
        .route("/api/v1/folha/{competencia}/atestados", get(rotas_folha::atestados_folha))
        .route("/api/v1/folha/{competencia}/atestados.zip", get(rotas_folha::atestados_folha_zip))
        .route("/api/v1/folha/{competencia}/linhas/{vinculo_id}", put(rotas_folha::marcar_lancado_folha))
        .route("/api/v1/folha/{competencia}/complemento", get(rotas_folha::complemento_folha))
        .route(
            "/api/v1/folha/{competencia}/complemento/{vinculo_id}",
            put(rotas_folha::marcar_complemento_folha),
        )
        .route("/api/v1/documentos/{id}/sugestoes", get(docs::sugestoes))
        .route("/api/v1/documentos/{id}/classificar", post(docs::classificar))
        .route("/api/v1/documentos/{id}/fora-de-escopo", post(docs::fora_de_escopo))
        .route("/api/v1/documentos/{id}/descartar", post(docs::descartar))
        .route("/api/v1/documentos/{id}/descartar-duplicata", post(docs::descartar_duplicata))
        .route("/api/v1/documentos/{id}/manter-duplicata", post(docs::manter_duplicata))
        .route("/api/v1/documentos/{id}/paginas/{n}/arquivo", get(docs::abrir_pagina))
        .route("/api/v1/quadro", get(escala::quadro))
        .route("/api/v1/quadro/movimentos", post(escala::mover))
        .route("/api/v1/atestados", post(docs::criar_atestado))
        .route("/api/v1/documento-palavras", get(docs::listar_palavras).post(docs::criar_palavra))
        .route("/api/v1/documento-palavras/{id}", patch(docs::alterar_palavra).delete(docs::excluir_palavra))
        .route("/api/v1/documentos/{id}", get(ficha::ver_documento).patch(ficha::alterar_documento))
        .route("/api/v1/documentos/{id}/versoes", post(ficha::nova_versao_documento))
        .route("/api/v1/documentos/{id}/lixeira", post(ficha::documento_para_lixeira))
        .route("/api/v1/documentos/{id}/restaurar", post(ficha::restaurar_documento))
        .route("/api/v1/documentos/{id}/ligacoes", post(ficha::ligar_documento))
        .route("/api/v1/documento-ligacoes/{id}", delete(ficha::desligar_documento))
        .route("/api/v1/documentos/{id}/arquivo", get(ficha::abrir_arquivo))
        .route("/api/v1/vinculos/{id}/desligar", post(pessoas::desligar))
        .route("/api/v1/vinculos/{id}/admissao", post(pessoas::corrigir_admissao))
        .route(
            "/api/v1/vinculos/{id}/cargo",
            post(pessoas::alterar_cargo_vinculo).put(pessoas::substituir_cargos),
        )
        .route(
            "/api/v1/vinculos/{id}/escala",
            post(pessoas::alterar_escala_vinculo).put(pessoas::substituir_escalas),
        )
        .route(
            "/api/v1/vinculos/{id}/salario",
            post(pessoas::alterar_salario_vinculo).put(pessoas::substituir_salarios),
        )
        .route("/api/v1/linha-do-tempo", get(pessoas::linha_do_tempo))
        .route("/api/v1/linha-do-tempo/faixas", get(pessoas::linha_do_tempo_faixas))
        .route("/api/v1/vinculos/{id}/cargo/periodo", post(pessoas::periodo_cargo_vinculo))
        .route("/api/v1/vinculos/{id}/escala/periodo", post(pessoas::periodo_escala_vinculo))
        .route("/api/v1/vinculos/{id}/departamento/periodo", post(pessoas::periodo_departamento_vinculo))
        .route("/api/v1/vinculos/{id}/salario/periodo", post(pessoas::periodo_salario_vinculo))
        .route(
            "/api/v1/vigencias/{tabela}/{id}",
            patch(pessoas::ajustar_linha).delete(pessoas::excluir_linha),
        )
        .route("/api/v1/cargos", get(pessoas::listar_cargos).post(pessoas::criar_cargo))
        .route("/api/v1/cargos/{id}", patch(pessoas::alterar_cargo))
        .route("/api/v1/cargos/{id}/salario", post(pessoas::alterar_salario_cargo))
        .route("/api/v1/equipes", get(pessoas::listar_equipes).post(pessoas::criar_equipe))
        .route("/api/v1/equipes/{id}", patch(pessoas::alterar_equipe))
        .route("/api/v1/equipes/{id}/ancora", post(pessoas::alterar_ancora))
        .route("/api/v1/equipes/{id}/lider", post(pessoas::alterar_lider))
        .route("/api/v1/agora", get(escala::agora))
        .route("/api/v1/escala/calendario", get(escala::calendario))
        .route("/api/v1/escala/trocas/previa", post(escala::previa_troca))
        .route("/api/v1/escala/trocas", post(escala::registrar_troca))
        .route("/api/v1/escala/{dia}", get(escala::escala_do_dia))
        .route("/api/v1/feriados", get(escala::listar_feriados).post(escala::criar_feriado))
        .route("/api/v1/feriados/sugestoes", get(escala::sugestoes_feriados))
        .route(
            "/api/v1/instituicao/local",
            get(escala::ver_local_instituicao).patch(escala::alterar_local_instituicao),
        )
        .route("/api/v1/feriados/{id}", patch(escala::alterar_feriado).delete(escala::excluir_feriado))
        .route(
            "/api/v1/instalacao",
            get(contas::ver_instalacao).post(contas::instalar).patch(contas::renomear_instituicao),
        )
        .route("/api/v1/convites", get(contas::listar_convites).post(contas::criar_convite))
        .route("/api/v1/convites/consultar", post(contas::consultar_link))
        .route("/api/v1/convites/aceitar", post(contas::aceitar_link))
        .route("/api/v1/convites/{id}", delete(contas::revogar_convite))
        .route("/api/v1/usuarios", get(contas::listar_usuarios))
        .route("/api/v1/usuarios/{id}", axum::routing::patch(contas::alterar_usuario))
        .route("/api/v1/usuarios/{id}/pessoa", axum::routing::put(contas::vincular_pessoa))
        .route("/api/v1/usuarios/{id}/redefinicao", post(contas::gerar_redefinicao))
        .route("/api/v1/usuarios/{id}/sessoes", get(contas::sessoes_do_usuario))
        .route("/api/v1/usuarios/{id}/sessoes/{sid}", delete(contas::encerrar_sessao_do_usuario))
        .route("/api/v1/sistema/protecao", get(protecao))
        .route("/api/v1/sistema/estado", get(estado_sistema))
        // Rota de API desconhecida responde JSON, nunca a página da SPA.
        // Share Target sem service worker ativo: volta para a captura, sem ler o corpo.
        .route("/compartilhar", post(compartilhar_sem_service_worker))
        .route("/api", any(nao_encontrado))
        .route("/api/{*resto}", any(nao_encontrado));
    if let Some(dir) = &estado.config.dir_web {
        let index = dir.join("index.html");
        app = app.fallback_service(ServeDir::new(dir).fallback(ServeFile::new(index)));
    }
    app.layer(middleware::from_fn_with_state(estado.clone(), conferir_origem))
        .layer(middleware::from_fn(cabecalhos_seguranca))
        .layer(middleware::from_fn(comprimir))
        .layer(middleware::from_fn(registrar_requisicao))
        .with_state(estado)
}

async fn compartilhar_sem_service_worker() -> Response {
    (StatusCode::SEE_OTHER, [(header::LOCATION, "/capturar?compartilhado=falhou")]).into_response()
}

async fn nao_encontrado() -> Erro {
    Erro::NaoEncontrado
}

// ---------- camadas ----------

/// Uma linha de log por requisição, com o padrão da rota (nunca o caminho: nada de id, busca ou
/// dado pessoal). As sondas de saúde que dão certo ficam de fora.
async fn registrar_requisicao(req: Request, next: Next) -> Response {
    let metodo = req.method().clone();
    let rota = req.extensions().get::<MatchedPath>().map(|m| m.as_str().to_string());
    let inicio = Instant::now();
    let resp = next.run(req).await;
    let rota = rota.as_deref().unwrap_or("(estático)");
    if !(rota.starts_with("/health") && resp.status().is_success()) {
        tracing::info!(
            metodo = %metodo,
            rota,
            status = resp.status().as_u16(),
            ms = inicio.elapsed().as_millis() as u64,
            "requisição"
        );
    }
    resp
}

/// Menor resposta que vale comprimir.
const MINIMO_PARA_COMPRIMIR: usize = 1024;

/// gzip no que é texto (JSON, JS, CSS): o acesso é pela rede, muitas vezes do celular.
async fn comprimir(req: Request, next: Next) -> Response {
    let aceita =
        req.method() == Method::GET
            && req.headers().get(header::ACCEPT_ENCODING).and_then(|v| v.to_str().ok()).is_some_and(|v| {
                v.split(',').map(str::trim).any(|e| e == "gzip" || e.starts_with("gzip;q=1"))
            });
    let resp = next.run(req).await;
    let texto = resp.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|t| {
        t.starts_with("text/")
            || ["application/json", "application/javascript", "application/manifest+json", "image/svg+xml"]
                .iter()
                .any(|x| t.starts_with(x))
    });
    if !aceita
        || !texto
        || resp.status() != StatusCode::OK
        || resp.headers().contains_key(header::CONTENT_ENCODING)
    {
        return resp;
    }
    let (mut partes, corpo) = resp.into_parts();
    let Ok(bytes) = axum::body::to_bytes(corpo, usize::MAX).await else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    if bytes.len() < MINIMO_PARA_COMPRIMIR {
        return Response::from_parts(partes, Body::from(bytes));
    }
    let original = bytes.clone();
    let comprimido = tokio::task::spawn_blocking(move || {
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(&original).and_then(|()| gz.finish())
    })
    .await;
    let Ok(Ok(comprimido)) = comprimido else {
        return Response::from_parts(partes, Body::from(bytes));
    };
    partes.headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    partes.headers.insert(header::VARY, HeaderValue::from_static("accept-encoding"));
    partes.headers.remove(header::CONTENT_LENGTH);
    partes.headers.remove(header::ACCEPT_RANGES);
    Response::from_parts(partes, Body::from(comprimido))
}

/// Recusa requisições que alteram dados vindas de outra origem (defesa contra CSRF,
/// em conjunto com o cookie `SameSite=Lax`).
async fn conferir_origem(State(estado): State<Estado>, req: Request, next: Next) -> Response {
    let seguro = matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS)
        // Só redireciona, sem ler nem gravar nada (o sistema pode mandar `Origin: null`).
        || req.uri().path() == "/compartilhar";
    if !seguro {
        let origem = req.headers().get(header::ORIGIN).and_then(|v| v.to_str().ok());
        let aceita = origem.is_some_and(|o| estado.config.origens.iter().any(|p| p == o));
        if !aceita {
            return (
                StatusCode::FORBIDDEN,
                Json(CorpoErro {
                    erro: "origem_recusada".into(),
                    mensagem: "Origem da requisição não permitida.".into(),
                    dados: None,
                }),
            )
                .into_response();
        }
    }
    next.run(req).await
}

async fn cabecalhos_seguranca(req: Request, next: Next) -> Response {
    // Os arquivos de `/assets/` têm hash no nome: podem ficar em cache para sempre.
    let imutavel = req.uri().path().starts_with("/assets/");
    let previa = req.uri().path() == "/previa.html";
    let mut resp = next.run(req).await;
    let ok = resp.status().is_success();
    let h = resp.headers_mut();
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    if previa {
        h.insert("x-frame-options", HeaderValue::from_static("SAMEORIGIN"));
        h.insert("content-security-policy", HeaderValue::from_static(CSP_PREVIA));
    } else {
        h.insert("x-frame-options", HeaderValue::from_static("DENY"));
        // Uma rota pode definir política própria (ex.: arquivos); senão vale o padrão.
        h.entry("content-security-policy").or_insert(HeaderValue::from_static(CSP));
    }
    // A prévia tem origem opaca: scripts e estilos vêm por CORS com `Origin: null`. São
    // estáticos públicos, sem credencial.
    if imutavel {
        h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    }
    if imutavel && ok {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable"));
    } else {
        h.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
    }
    resp
}

// ---------- sessão ----------

fn token_do_cookie(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|par| par.trim().split_once('='))
        .find(|(nome, _)| *nome == COOKIE_SESSAO)
        .map(|(_, valor)| valor.to_string())
        .filter(|v| !v.is_empty())
}

pub(crate) fn cookie_sessao(config: &Config, token: &str, max_age: u64) -> HeaderValue {
    let seguro = if config.cookie_seguro { "; Secure" } else { "" };
    HeaderValue::from_str(&format!(
        "{COOKIE_SESSAO}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{seguro}"
    ))
    .expect("cookie é ASCII")
}

/// Sessão válida, **mesmo com troca de senha pendente**. Use só em rotas que a troca precisa
/// (ver quem sou, trocar a senha, sair).
pub struct Sessao(pub UsuarioSessao);

impl FromRequestParts<Estado> for Sessao {
    type Rejection = Erro;

    async fn from_request_parts(parts: &mut Parts, estado: &Estado) -> Result<Self, Self::Rejection> {
        let token = token_do_cookie(&parts.headers).ok_or(Erro::NaoAutenticado)?;
        let sessao =
            estado.banco.ler(move |c| auth::buscar_sessao(c, &token)).await?.ok_or(Erro::NaoAutenticado)?;
        if auth::precisa_renovar(&sessao) {
            let id = sessao.sessao_id.clone();
            let duracao = estado.config.duracao_sessao;
            estado.banco.escrever(move |tx| auth::renovar_sessao(tx, &id, duracao)).await?;
        }
        Ok(Sessao(sessao))
    }
}

/// Usuário autenticado e sem troca de senha pendente. É o extrator padrão das rotas de dados.
pub struct Autenticado(pub UsuarioSessao);

impl FromRequestParts<Estado> for Autenticado {
    type Rejection = Erro;

    async fn from_request_parts(parts: &mut Parts, estado: &Estado) -> Result<Self, Self::Rejection> {
        let Sessao(sessao) = Sessao::from_request_parts(parts, estado).await?;
        if sessao.trocar_senha {
            return Err(Erro::TrocaDeSenhaPendente);
        }
        Ok(Autenticado(sessao))
    }
}

// ---------- handlers ----------

/// Prontidão do servidor: banco respondendo e diretório de documentos acessível.
#[derive(Serialize, utoipa::ToSchema)]
pub struct Prontidao {
    pub banco: bool,
    pub disco: bool,
}

#[utoipa::path(get, path = "/health/ready", tag = "saúde",
    responses(
        (status = 200, description = "Pronto", body = Prontidao),
        (status = 503, description = "Banco ou disco indisponível", body = Prontidao),
    ))]
pub async fn pronto(State(estado): State<Estado>) -> Response {
    let banco = estado.banco.ler(|c| Ok(c.query_row("SELECT 1", [], |r| r.get::<_, i64>(0))?)).await.is_ok();
    let disco = estado.blobs.existe_raiz();
    let status = if banco && disco { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    (status, Json(Prontidao { banco, disco })).into_response()
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct PedidoEntrar {
    pub login: String,
    pub senha: String,
    /// Nome do aparelho, para o usuário reconhecer a sessão depois.
    #[serde(default)]
    pub dispositivo: String,
}

#[utoipa::path(post, path = "/api/v1/sessao", tag = "sessão",
    request_body = PedidoEntrar,
    responses(
        (status = 200, description = "Sessão aberta; o cookie vem em `Set-Cookie`", body = UsuarioSessao),
        (status = 401, description = "Login ou senha não conferem", body = CorpoErro),
        (status = 429, description = "Bloqueado por excesso de tentativas", body = CorpoErro),
    ))]
pub async fn entrar(State(estado): State<Estado>, Json(p): Json<PedidoEntrar>) -> Result<Response, Erro> {
    if estado.limitador.bloqueado(&p.login) {
        return Err(Erro::MuitasTentativas);
    }
    let duracao = estado.config.duracao_sessao;
    let login = p.login.clone();
    let resultado = estado
        .banco
        .escrever(move |tx| auth::entrar(tx, &p.login, &p.senha, &p.dispositivo, duracao))
        .await?;
    let Some(sessao) = resultado else {
        estado.limitador.registrar_falha(&login);
        return Err(Erro::NaoAutenticado);
    };
    estado.limitador.limpar(&login);
    let cookie = cookie_sessao(&estado.config, &sessao.token, duracao.as_secs());
    Ok(([(header::SET_COOKIE, cookie)], Json(sessao.usuario)).into_response())
}

#[utoipa::path(delete, path = "/api/v1/sessao", tag = "sessão",
    security(("sessao" = [])),
    responses(
        (status = 204, description = "Sessão encerrada"),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
    ))]
pub async fn sair(State(estado): State<Estado>, Sessao(sessao): Sessao) -> Result<Response, Erro> {
    estado.banco.escrever(move |tx| auth::sair(tx, &sessao)).await?;
    let cookie = cookie_sessao(&estado.config, "", 0);
    Ok(([(header::SET_COOKIE, cookie)], StatusCode::NO_CONTENT).into_response())
}

#[utoipa::path(get, path = "/api/v1/eu", tag = "sessão",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Usuário da sessão atual", body = UsuarioSessao),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
    ))]
pub async fn eu(Sessao(sessao): Sessao) -> Json<UsuarioSessao> {
    Json(sessao)
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct PedidoTrocarSenha {
    pub senha_atual: String,
    pub senha_nova: String,
}

#[utoipa::path(post, path = "/api/v1/eu/senha", tag = "sessão",
    security(("sessao" = [])),
    request_body = PedidoTrocarSenha,
    responses(
        (status = 200, description = "Senha trocada; as outras sessões do usuário foram encerradas", body = UsuarioSessao),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 422, description = "Senha atual errada ou senha nova fora da política", body = CorpoErro),
        (status = 429, description = "Bloqueado por excesso de tentativas", body = CorpoErro),
    ))]
pub async fn trocar_senha(
    State(estado): State<Estado>,
    Sessao(sessao): Sessao,
    Json(p): Json<PedidoTrocarSenha>,
) -> Result<Json<UsuarioSessao>, Erro> {
    // A senha atual errada conta no mesmo limite do login: a sessão não vira atalho para adivinhar.
    if estado.limitador.bloqueado(&sessao.login) {
        return Err(Erro::MuitasTentativas);
    }
    let s = sessao.clone();
    let resultado =
        estado.banco.escrever(move |tx| auth::trocar_senha(tx, &s, &p.senha_atual, &p.senha_nova)).await?;
    match resultado {
        TrocaSenha::Feita => {
            estado.limitador.limpar(&sessao.login);
            Ok(Json(UsuarioSessao { trocar_senha: false, ..sessao }))
        }
        TrocaSenha::SenhaAtualErrada => {
            estado.limitador.registrar_falha(&sessao.login);
            Err(Erro::Invalido("a senha atual não confere".into()))
        }
    }
}

#[utoipa::path(get, path = "/api/v1/sistema/protecao", tag = "sistema",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Selo de backup", body = Protecao),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Sem permissão ou troca de senha pendente", body = CorpoErro),
    ))]
pub async fn protecao(State(estado): State<Estado>, _: Autenticado) -> Result<Json<Protecao>, Erro> {
    Ok(Json(estado.banco.ler(sistema::protecao).await?))
}

#[utoipa::path(get, path = "/api/v1/sistema/estado", tag = "sistema",
    security(("sessao" = [])),
    responses(
        (status = 200, description = "Estado do sistema (só Direção)", body = EstadoSistema),
        (status = 401, description = "Sem sessão válida", body = CorpoErro),
        (status = 403, description = "Sem permissão ou troca de senha pendente", body = CorpoErro),
    ))]
pub async fn estado_sistema(
    State(estado): State<Estado>,
    Autenticado(usuario): Autenticado,
) -> Result<Json<EstadoSistema>, Erro> {
    if !usuario.papel.administra_plataforma() {
        return Err(Erro::Proibido);
    }
    let config = estado.config.clone();
    let iniciado_em = estado.iniciado_em.clone();
    let r = estado
        .banco
        .ler(move |c| sistema::estado(c, &config.dir_snapshots(), &config.dir_dados, &iniciado_em))
        .await?;
    Ok(Json(r))
}
