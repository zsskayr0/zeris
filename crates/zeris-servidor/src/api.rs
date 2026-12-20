//! Contrato OpenAPI gerado do código. A interface gera os tipos TypeScript a partir dele
//! (`web/src/api/openapi.json` → `schema.d.ts`); nada é digitado à mão dos dois lados.

use utoipa::openapi::security::{ApiKey, ApiKeyValue, SecurityScheme};
use utoipa::{Modify, OpenApi};

use crate::http::{self, COOKIE_SESSAO};
use crate::rotas_contas as contas;
use crate::rotas_documentos as docs;
use crate::rotas_escala as escala;
use crate::rotas_ficha as ficha;
use crate::rotas_pessoas as pessoas;

#[derive(OpenApi)]
#[openapi(
    info(title = "ZERIS", description = "API do ZERIS. Mesma origem da interface; autenticação por cookie de sessão."),
    paths(
        http::pronto,
        http::entrar,
        http::sair,
        http::eu,
        http::trocar_senha,
        contas::minhas_sessoes,
        contas::minhas_preferencias,
        contas::alterar_minhas_preferencias,
        contas::encerrar_minha_sessao,
        contas::enviar_minha_foto,
        contas::remover_minha_foto,
        contas::ver_foto,
        contas::ver_instalacao,
        contas::instalar,
        contas::renomear_instituicao,
        contas::consultar_link,
        contas::aceitar_link,
        contas::listar_convites,
        contas::criar_convite,
        contas::revogar_convite,
        contas::listar_usuarios,
        contas::alterar_usuario,
        contas::vincular_pessoa,
        contas::gerar_redefinicao,
        contas::sessoes_do_usuario,
        contas::encerrar_sessao_do_usuario,
        pessoas::listar,
        pessoas::criar,
        pessoas::buscar_readmissao,
        pessoas::perfil,
        pessoas::alterar_campo,
        pessoas::revelar,
        pessoas::readmitir,
        pessoas::desligar,
        pessoas::corrigir_admissao,
        pessoas::alterar_cargo_vinculo,
        pessoas::alterar_escala_vinculo,
        pessoas::alterar_salario_vinculo,
        pessoas::linha_do_tempo,
        pessoas::linha_do_tempo_faixas,
        pessoas::periodo_cargo_vinculo,
        pessoas::periodo_escala_vinculo,
        pessoas::periodo_departamento_vinculo,
        pessoas::periodo_salario_vinculo,
        pessoas::ajustar_linha,
        pessoas::excluir_linha,
        pessoas::excluir_vinculo,
        pessoas::substituir_cargos,
        pessoas::substituir_escalas,
        pessoas::substituir_salarios,
        pessoas::substituir_departamentos,
        pessoas::substituir_elegibilidades,
        pessoas::listar_cargos,
        pessoas::criar_cargo,
        pessoas::alterar_cargo,
        pessoas::alterar_salario_cargo,
        pessoas::listar_equipes,
        pessoas::criar_equipe,
        pessoas::alterar_equipe,
        pessoas::alterar_ancora,
        pessoas::alterar_lider,
        pessoas::alterar_departamento_vinculo,
        pessoas::alterar_elegibilidade_vinculo,
        ficha::listas,
        ficha::sugerir_matricula,
        ficha::corrigir_matricula,
        ficha::alterar_campo_vinculo,
        ficha::listar_departamentos,
        ficha::criar_departamento,
        ficha::alterar_departamento,
        ficha::listar_sindicatos,
        ficha::buscar_municipios,
        ficha::buscar_cep,
        ficha::criar_sindicato,
        ficha::alterar_sindicato,
        ficha::criar_contato,
        ficha::alterar_contato,
        ficha::excluir_contato,
        ficha::criar_dependente,
        ficha::alterar_dependente,
        ficha::excluir_dependente,
        ficha::definir_experiencia,
        ficha::excluir_experiencia,
        ficha::prorrogar,
        ficha::excluir_prorrogacao,
        ficha::criar_beneficio,
        ficha::alterar_beneficio,
        ficha::excluir_beneficio,
        ficha::criar_adicional,
        ficha::alterar_adicional,
        ficha::excluir_adicional,
        ficha::listar_tipos_ocorrencia,
        ficha::criar_tipo_ocorrencia,
        ficha::alterar_tipo_ocorrencia,
        ficha::criar_ocorrencia,
        ficha::alterar_ocorrencia,
        ficha::excluir_ocorrencia,
        ficha::listar_categorias,
        ficha::criar_categoria,
        ficha::alterar_categoria,
        ficha::enviar_arquivo,
        ficha::listar_documentos,
        ficha::criar_documento,
        ficha::ver_documento,
        ficha::alterar_documento,
        ficha::nova_versao_documento,
        ficha::documento_para_lixeira,
        ficha::restaurar_documento,
        ficha::ligar_documento,
        ficha::desligar_documento,
        ficha::abrir_arquivo,
        docs::enviar_a_classificar,
        docs::fila_a_classificar,
        docs::aplicar_selecionados,
        crate::rotas_concessoes::listar_concessoes,
        crate::rotas_concessoes::conceder,
        crate::rotas_concessoes::revogar_concessao,
        crate::rotas_folha::folha_do_mes,
        crate::rotas_folha::marcar_lancado_folha,
        crate::rotas_folha::complemento_folha,
        crate::rotas_folha::marcar_complemento_folha,
        crate::rotas_folha::atestados_folha,
        crate::rotas_folha::atestados_folha_zip,
        crate::rotas_folha::rubricas_folha,
        crate::rotas_folha::alterar_rubricas_folha,
        crate::rotas_paralelo::paralelo_da_competencia,
        crate::rotas_paralelo::enviar_paralelo,
        crate::rotas_paralelo::mapear_coluna_paralelo,
        crate::rotas_paralelo::casar_nome_paralelo,
        crate::rotas_paralelo::classificar_paralelo,
        crate::rotas_paralelo::csv_paralelo,
        crate::rotas_documentos_massa::sugestoes_da_pasta,
        crate::rotas_documentos_massa::aceitar_sugestoes,
        crate::rotas_documentos_massa::desfazer_lote_documentos,
        crate::rotas_documentos_massa::listar_importacoes_documentos,
        crate::rotas_documentos_massa::cruzamento_de_atestados,
        docs::sugestoes,
        docs::classificar,
        docs::fora_de_escopo,
        docs::descartar,
        docs::descartar_duplicata,
        docs::manter_duplicata,
        docs::criar_atestado,
        docs::acervo,
        docs::abrir_pagina,
        docs::listar_palavras,
        docs::criar_palavra,
        docs::alterar_palavra,
        docs::excluir_palavra,
        escala::agora,
        escala::escala_do_dia,
        escala::listar_feriados,
        escala::sugestoes_feriados,
        escala::criar_feriado,
        escala::alterar_feriado,
        escala::excluir_feriado,
        escala::ver_local_instituicao,
        escala::alterar_local_instituicao,
        escala::quadro,
        escala::mover,
        crate::rotas_lote::previa_lote,
        crate::rotas_lote::aplicar_lote,
        crate::rotas_lote::desfazer_lote,
        crate::rotas_lote::exportar,
        crate::rotas_lote::previa_mescla,
        crate::rotas_lote::mesclar,
        crate::rotas_ocorrencias::listar,
        crate::rotas_ocorrencias::exportar,
        crate::rotas_ocorrencias::criar,
        crate::rotas_ocorrencias::previa,
        crate::rotas_ocorrencias::uma,
        crate::rotas_ocorrencias::editar,
        crate::rotas_ocorrencias::excluir,
        crate::rotas_ocorrencias::desfazer,
        crate::rotas_ocorrencias::sugestoes,
        crate::rotas_ocorrencias::previa_colagem,
        crate::rotas_ocorrencias::gravar_colagem,
        crate::rotas_ocorrencias::anexar,
        crate::rotas_ocorrencias::zip_atestados,
        crate::rotas_ocorrencias::listar_fornecedores,
        crate::rotas_ocorrencias::criar_fornecedor,
        crate::rotas_ocorrencias::alterar_fornecedor,
        crate::rotas_ocorrencias::listar_parametros,
        crate::rotas_ocorrencias::impacto_parametro,
        crate::rotas_livro::lancar,
        crate::rotas_livro::estornar,
        crate::rotas_livro::listar_extras,
        crate::rotas_livro::quitar_extras,
        crate::rotas_livro::extrato,
        crate::rotas_livro::exportar_extrato,
        crate::rotas_apuracao::calcular_apuracao,
        crate::rotas_apuracao::ver_apuracao,
        crate::rotas_apuracao::ajustar_item_apuracao,
        crate::rotas_apuracao::exportar_apuracao,
        crate::rotas_apuracao::previsto_da_pessoa,
        crate::rotas_fechamento::ver_fechamento,
        crate::rotas_fechamento::aprovar_fechamento,
        crate::rotas_fechamento::ciente_pendencia_fechamento,
        crate::rotas_fechamento::marcar_fechamento_enviado,
        crate::rotas_fechamento::ver_deriva_fechamento,
        crate::rotas_fechamento::retificar_fechamento,
        crate::rotas_fechamento::levar_deriva_fechamento,
        crate::rotas_fechamento::ver_versao_fechamento,
        crate::rotas_fechamento::listar_compensacoes,
        crate::rotas_fechamento::lancar_compensacao,
        crate::rotas_fechamento::dispensar_compensacao,
        crate::rotas_ocorrencias::alterar_parametro,
        crate::rotas_importacao::enviar,
        crate::rotas_importacao::modelo_xlsx,
        crate::rotas_importacao::modelo_csv,
        crate::rotas_importacao::listar,
        crate::rotas_importacao::uma,
        crate::rotas_importacao::decidir,
        crate::rotas_importacao::aplicar,
        crate::rotas_importacao::cancelar,
        crate::rotas_importacao::relatorio,
        crate::rotas_escala::calendario,
        crate::rotas_escala::previa_troca,
        crate::rotas_escala::registrar_troca,
        http::protecao,
        http::estado_sistema,
    ),
    // Tipos usados só em parâmetros de query (os de corpo entram sozinhos).
    components(schemas(
        crate::rotas_pessoas::LacunaDto,
        crate::pessoas::Visao,
        zeris_dominio::TipoVinculo,
        zeris_dominio::Situacao,
        crate::acervo::SituacaoPessoaFiltro,
        crate::acervo::FiltroValidade,
        crate::documentos::OrigemDocumento,
        crate::documentos::EstadoDocumento,
        crate::exportacao::Formato,
        crate::parametros::Chave,
    )),
    modifiers(&CookieDeSessao),
)]
pub struct Api;

struct CookieDeSessao;

impl Modify for CookieDeSessao {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let componentes = openapi.components.get_or_insert_with(Default::default);
        componentes.add_security_scheme(
            "sessao",
            SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new(COOKIE_SESSAO))),
        );
    }
}

/// JSON do contrato, com fim de linha `\n`, no formato versionado em `web/src/api/openapi.json`.
pub fn json() -> String {
    let mut s = Api::openapi().to_pretty_json().expect("contrato serializável");
    s.push('\n');
    s
}

#[cfg(test)]
mod testes {
    use std::path::PathBuf;

    /// Parâmetro de caminho precisa estar no caminho: um `IntoParams` sem
    /// `#[into_params(parameter_in = Query)]` vira `path` e o cliente não consegue mandar `?x=`.
    #[test]
    fn parametros_de_caminho_aparecem_no_caminho() {
        let c: serde_json::Value = serde_json::from_str(&super::json()).unwrap();
        let mut errados = Vec::new();
        for (caminho, operacoes) in c["paths"].as_object().unwrap() {
            for (metodo, op) in operacoes.as_object().unwrap() {
                for p in op["parameters"].as_array().into_iter().flatten() {
                    let nome = p["name"].as_str().unwrap();
                    if p["in"] == "path" && !caminho.contains(&format!("{{{nome}}}")) {
                        errados.push(format!("{metodo} {caminho}: {nome}"));
                    }
                }
            }
        }
        assert!(errados.is_empty(), "parâmetros de caminho fora do caminho: {errados:?}");
    }

    /// `operationId` repetido faz o `openapi-typescript` sobrescrever uma operação com a outra
    /// (handlers de módulos diferentes com o mesmo nome de função): use `operation_id = "..."`.
    #[test]
    fn operation_ids_sao_unicos() {
        let c: serde_json::Value = serde_json::from_str(&super::json()).unwrap();
        let mut vistos = std::collections::HashMap::<String, String>::new();
        let mut repetidos = Vec::new();
        for (caminho, operacoes) in c["paths"].as_object().unwrap() {
            for (metodo, op) in operacoes.as_object().unwrap() {
                let Some(id) = op["operationId"].as_str() else { continue };
                if let Some(outro) = vistos.insert(id.to_string(), format!("{metodo} {caminho}")) {
                    repetidos.push(format!("{id}: {outro} e {metodo} {caminho}"));
                }
            }
        }
        assert!(repetidos.is_empty(), "operationId repetido: {repetidos:?}");
    }

    /// Enums feitos por macro: o contrato precisa trazer o código do fio (o `serde(rename)`),
    /// não o nome da variante.
    #[test]
    fn enums_de_macro_usam_o_codigo_do_fio() {
        use zeris_dominio::ficha::{CorRaca, Escolaridade, Uf};

        use crate::pessoas::{CampoPessoa, CampoVinculo};

        let c: serde_json::Value = serde_json::from_str(&super::json()).unwrap();
        let valores = |nome: &str| -> Vec<String> {
            c["components"]["schemas"][nome]["enum"]
                .as_array()
                .unwrap_or_else(|| panic!("{nome} sem enum no contrato"))
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect()
        };
        let codigos = |v: Vec<&str>| v.into_iter().map(str::to_string).collect::<Vec<_>>();
        assert_eq!(valores("Uf"), codigos(Uf::TODOS.iter().map(|x| x.codigo()).collect()));
        assert_eq!(
            valores("Escolaridade"),
            codigos(Escolaridade::TODOS.iter().map(|x| x.codigo()).collect())
        );
        assert_eq!(valores("CorRaca"), codigos(CorRaca::TODOS.iter().map(|x| x.codigo()).collect()));
        assert_eq!(
            valores("CampoPessoa"),
            codigos(CampoPessoa::TODOS.iter().map(|x| x.como_str()).collect())
        );
        assert_eq!(
            valores("CampoVinculo"),
            codigos(CampoVinculo::TODOS.iter().map(|x| x.como_str()).collect())
        );
    }

    #[test]
    fn contrato_versionado_esta_atualizado() {
        let caminho = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/src/api/openapi.json");
        let versionado = std::fs::read_to_string(&caminho).unwrap_or_default().replace("\r\n", "\n");
        assert!(
            versionado == super::json(),
            "o contrato em web/src/api/openapi.json está desatualizado; rode `npm run gerar:api` em web/"
        );
    }
}
