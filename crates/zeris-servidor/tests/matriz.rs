//! Matriz papel × rota (critério de aceite da F0, ADR 0013).
//!
//! Percorre **todas** as operações do contrato OpenAPI e confere o status de cada uma para o
//! anônimo, para cada papel e para quem está com a troca de senha pendente. Falha se o contrato
//! ganhar uma rota sem entrada em [`MATRIZ`] (ou se a matriz citar uma rota que não existe).
//!
//! Cada chamada usa uma sessão nova, aberta direto no banco, e alvos criados na hora: rotas que
//! encerram a sessão ou revogam algo não atrapalham as seguintes.

use std::collections::BTreeSet;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;
use zeris_dominio::Papel;
use zeris_servidor::blobs::ArmazemBlobs;
use zeris_servidor::config::Config;
use zeris_servidor::db::Banco;
use zeris_servidor::erro::Erro;
use zeris_servidor::http::{Estado, rotas};
const TIPO_EXTRA_MATRIZ: &str = "01a25104-d19a-701a-801a-00000000001a";

use zeris_servidor::{
    apuracao, auth, cadastros, contas, documentos, escala, fechamento, ficha, fornecedores, foto, grade,
    importacao_ocorrencias, livro, lote, migracoes, ocorrencias, pessoas, triagem,
};

const ORIGEM: &str = "http://127.0.0.1:8480";
const SENHA: &str = "senha-sintetica-123";

/// Quem pode chamar a rota.
#[derive(Debug, Clone, Copy)]
enum Acesso {
    /// Qualquer um, sem sessão.
    Publico,
    /// Qualquer sessão válida, mesmo com troca de senha pendente (extrator `Sessao`).
    Sessao,
    /// Sessão válida e sem troca pendente, qualquer papel (extrator `Autenticado`).
    Autenticado,
    /// Direção e Administrativo (quem edita dados), sem troca pendente.
    Edicao,
    /// Só Direção, sem troca pendente.
    Direcao,
}

/// `(método, caminho do contrato, acesso, status de quem pode)`.
const MATRIZ: &[(&str, &str, Acesso, u16)] = &[
    ("get", "/health/ready", Acesso::Publico, 200),
    ("post", "/api/v1/sessao", Acesso::Publico, 200),
    ("delete", "/api/v1/sessao", Acesso::Sessao, 204),
    ("get", "/api/v1/eu", Acesso::Sessao, 200),
    ("post", "/api/v1/eu/senha", Acesso::Sessao, 200),
    ("get", "/api/v1/eu/sessoes", Acesso::Autenticado, 200),
    ("delete", "/api/v1/eu/sessoes/{id}", Acesso::Autenticado, 204),
    ("get", "/api/v1/eu/preferencias", Acesso::Autenticado, 200),
    ("patch", "/api/v1/eu/preferencias", Acesso::Autenticado, 200),
    ("put", "/api/v1/eu/foto", Acesso::Autenticado, 200),
    ("delete", "/api/v1/eu/foto", Acesso::Autenticado, 204),
    ("get", "/api/v1/usuarios/{id}/foto", Acesso::Autenticado, 200),
    ("get", "/api/v1/sistema/protecao", Acesso::Autenticado, 200),
    ("get", "/api/v1/sistema/estado", Acesso::Direcao, 200),
    ("get", "/api/v1/instalacao", Acesso::Publico, 200),
    // Com usuários no banco, a configuração inicial responde 409 para todos (nunca 401/403).
    ("post", "/api/v1/instalacao", Acesso::Publico, 409),
    ("patch", "/api/v1/instalacao", Acesso::Direcao, 200),
    ("post", "/api/v1/convites/consultar", Acesso::Publico, 200),
    ("post", "/api/v1/convites/aceitar", Acesso::Publico, 200),
    ("get", "/api/v1/convites", Acesso::Direcao, 200),
    ("post", "/api/v1/convites", Acesso::Direcao, 200),
    ("delete", "/api/v1/convites/{id}", Acesso::Direcao, 204),
    ("get", "/api/v1/usuarios", Acesso::Direcao, 200),
    ("patch", "/api/v1/usuarios/{id}", Acesso::Direcao, 200),
    ("post", "/api/v1/usuarios/{id}/redefinicao", Acesso::Direcao, 200),
    ("get", "/api/v1/usuarios/{id}/sessoes", Acesso::Direcao, 200),
    ("delete", "/api/v1/usuarios/{id}/sessoes/{sid}", Acesso::Direcao, 204),
    // F1, fatia 1: pessoas, vínculos e cadastros.
    ("get", "/api/v1/pessoas", Acesso::Autenticado, 200),
    ("post", "/api/v1/pessoas", Acesso::Edicao, 201),
    ("post", "/api/v1/pessoas/readmissao/busca", Acesso::Edicao, 200),
    ("get", "/api/v1/pessoas/{id}", Acesso::Autenticado, 200),
    ("patch", "/api/v1/pessoas/{id}", Acesso::Edicao, 200),
    // Consulta não vê a classe `pessoal`: não revela CPF.
    ("post", "/api/v1/pessoas/{id}/revelar", Acesso::Edicao, 200),
    ("post", "/api/v1/pessoas/{id}/readmitir", Acesso::Edicao, 201),
    ("post", "/api/v1/vinculos/{id}/desligar", Acesso::Edicao, 200),
    ("post", "/api/v1/vinculos/{id}/admissao", Acesso::Direcao, 200),
    ("post", "/api/v1/vinculos/{id}/cargo", Acesso::Edicao, 200),
    ("post", "/api/v1/vinculos/{id}/escala", Acesso::Edicao, 200),
    ("post", "/api/v1/vinculos/{id}/salario", Acesso::Edicao, 200),
    ("get", "/api/v1/linha-do-tempo", Acesso::Autenticado, 200),
    ("get", "/api/v1/linha-do-tempo/faixas", Acesso::Autenticado, 200),
    ("post", "/api/v1/vinculos/{id}/cargo/periodo", Acesso::Edicao, 200),
    ("post", "/api/v1/vinculos/{id}/escala/periodo", Acesso::Edicao, 200),
    ("post", "/api/v1/vinculos/{id}/departamento/periodo", Acesso::Edicao, 200),
    ("post", "/api/v1/vinculos/{id}/salario/periodo", Acesso::Edicao, 200),
    ("patch", "/api/v1/vigencias/{tabela}/{id}", Acesso::Edicao, 204),
    ("delete", "/api/v1/vigencias/{tabela}/{id}", Acesso::Edicao, 204),
    ("delete", "/api/v1/vinculos/{id}", Acesso::Direcao, 200),
    ("put", "/api/v1/vinculos/{id}/cargo", Acesso::Edicao, 200),
    ("put", "/api/v1/vinculos/{id}/escala", Acesso::Edicao, 200),
    ("put", "/api/v1/vinculos/{id}/salario", Acesso::Edicao, 200),
    ("put", "/api/v1/vinculos/{id}/departamento", Acesso::Edicao, 200),
    ("put", "/api/v1/vinculos/{id}/elegibilidade", Acesso::Edicao, 200),
    ("get", "/api/v1/cargos", Acesso::Autenticado, 200),
    ("post", "/api/v1/cargos", Acesso::Direcao, 201),
    ("patch", "/api/v1/cargos/{id}", Acesso::Direcao, 200),
    ("post", "/api/v1/cargos/{id}/salario", Acesso::Direcao, 200),
    ("get", "/api/v1/equipes", Acesso::Autenticado, 200),
    ("post", "/api/v1/equipes", Acesso::Direcao, 201),
    ("patch", "/api/v1/equipes/{id}", Acesso::Direcao, 200),
    ("post", "/api/v1/equipes/{id}/ancora", Acesso::Direcao, 200),
    // F1, fatia 2: escala-base, "Agora", líder, adicionais e feriados.
    ("post", "/api/v1/equipes/{id}/lider", Acesso::Direcao, 200),
    ("get", "/api/v1/agora", Acesso::Autenticado, 200),
    ("get", "/api/v1/escala/{dia}", Acesso::Autenticado, 200),
    ("get", "/api/v1/feriados", Acesso::Autenticado, 200),
    ("post", "/api/v1/feriados", Acesso::Direcao, 201),
    ("get", "/api/v1/feriados/sugestoes", Acesso::Autenticado, 200),
    ("get", "/api/v1/instituicao/local", Acesso::Autenticado, 200),
    ("patch", "/api/v1/instituicao/local", Acesso::Direcao, 200),
    ("patch", "/api/v1/feriados/{id}", Acesso::Direcao, 200),
    ("delete", "/api/v1/feriados/{id}", Acesso::Direcao, 204),
    ("post", "/api/v1/vinculos/{id}/adicionais", Acesso::Edicao, 201),
    ("patch", "/api/v1/adicionais/{id}", Acesso::Edicao, 200),
    ("delete", "/api/v1/adicionais/{id}", Acesso::Edicao, 200),
    // F1, fatia 1b: ficha completa.
    ("get", "/api/v1/listas", Acesso::Autenticado, 200),
    ("get", "/api/v1/matriculas/sugestao", Acesso::Autenticado, 200),
    ("patch", "/api/v1/vinculos/{id}/matricula", Acesso::Direcao, 200),
    ("patch", "/api/v1/vinculos/{id}", Acesso::Edicao, 200),
    ("post", "/api/v1/vinculos/{id}/departamento", Acesso::Edicao, 200),
    ("get", "/api/v1/departamentos", Acesso::Autenticado, 200),
    ("post", "/api/v1/departamentos", Acesso::Direcao, 201),
    ("patch", "/api/v1/departamentos/{id}", Acesso::Direcao, 200),
    ("get", "/api/v1/sindicatos", Acesso::Autenticado, 200),
    ("get", "/api/v1/municipios", Acesso::Autenticado, 200),
    ("get", "/api/v1/cep/{cep}", Acesso::Autenticado, 200),
    ("post", "/api/v1/sindicatos", Acesso::Direcao, 201),
    ("patch", "/api/v1/sindicatos/{id}", Acesso::Direcao, 200),
    ("post", "/api/v1/pessoas/{id}/contatos-emergencia", Acesso::Edicao, 201),
    ("patch", "/api/v1/contatos-emergencia/{id}", Acesso::Edicao, 200),
    ("delete", "/api/v1/contatos-emergencia/{id}", Acesso::Edicao, 200),
    ("post", "/api/v1/pessoas/{id}/dependentes", Acesso::Edicao, 201),
    ("patch", "/api/v1/dependentes/{id}", Acesso::Edicao, 200),
    ("delete", "/api/v1/dependentes/{id}", Acesso::Edicao, 200),
    ("put", "/api/v1/vinculos/{id}/experiencia", Acesso::Edicao, 200),
    ("delete", "/api/v1/vinculos/{id}/experiencia", Acesso::Edicao, 200),
    ("post", "/api/v1/vinculos/{id}/experiencia/prorrogacoes", Acesso::Edicao, 201),
    ("delete", "/api/v1/prorrogacoes/{id}", Acesso::Edicao, 200),
    ("post", "/api/v1/vinculos/{id}/beneficios", Acesso::Edicao, 201),
    ("patch", "/api/v1/beneficios/{id}", Acesso::Edicao, 200),
    ("delete", "/api/v1/beneficios/{id}", Acesso::Edicao, 200),
    ("get", "/api/v1/ocorrencia-tipos", Acesso::Autenticado, 200),
    ("post", "/api/v1/ocorrencia-tipos", Acesso::Direcao, 201),
    ("patch", "/api/v1/ocorrencia-tipos/{id}", Acesso::Direcao, 200),
    ("post", "/api/v1/vinculos/{id}/ocorrencias", Acesso::Edicao, 201),
    ("patch", "/api/v1/ocorrencias/{id}", Acesso::Edicao, 200),
    ("delete", "/api/v1/ocorrencias/{id}", Acesso::Edicao, 200),
    ("get", "/api/v1/documento-categorias", Acesso::Autenticado, 200),
    ("post", "/api/v1/documento-categorias", Acesso::Direcao, 201),
    ("patch", "/api/v1/documento-categorias/{id}", Acesso::Direcao, 200),
    // F1, fatia 3 (D13): a Consulta só envia; listar e abrir documento é da Edição.
    ("post", "/api/v1/arquivos", Acesso::Autenticado, 201),
    ("get", "/api/v1/pessoas/{id}/documentos", Acesso::Edicao, 200),
    ("post", "/api/v1/pessoas/{id}/documentos", Acesso::Edicao, 201),
    ("get", "/api/v1/documentos/{id}", Acesso::Edicao, 200),
    ("patch", "/api/v1/documentos/{id}", Acesso::Edicao, 200),
    ("post", "/api/v1/documentos/{id}/versoes", Acesso::Edicao, 200),
    ("post", "/api/v1/documentos/{id}/lixeira", Acesso::Edicao, 200),
    ("post", "/api/v1/documentos/{id}/restaurar", Acesso::Edicao, 200),
    ("post", "/api/v1/documentos/{id}/ligacoes", Acesso::Edicao, 201),
    ("delete", "/api/v1/documento-ligacoes/{id}", Acesso::Edicao, 204),
    ("get", "/api/v1/documentos/{id}/arquivo", Acesso::Edicao, 200),
    ("get", "/api/v1/documentos", Acesso::Edicao, 200),
    ("post", "/api/v1/documentos/a-classificar", Acesso::Autenticado, 201),
    ("get", "/api/v1/documentos/a-classificar", Acesso::Edicao, 200),
    ("post", "/api/v1/documentos/a-classificar/aplicar", Acesso::Edicao, 200),
    ("get", "/api/v1/documentos/a-classificar/sugestoes-da-pasta", Acesso::Edicao, 200),
    ("post", "/api/v1/documentos/a-classificar/aceitar-sugestoes", Acesso::Edicao, 200),
    ("post", "/api/v1/documentos/lotes/{id}/desfazer", Acesso::Edicao, 200),
    ("get", "/api/v1/documentos/importacoes", Acesso::Edicao, 200),
    ("get", "/api/v1/documentos/cruzamento", Acesso::Edicao, 200),
    ("get", "/api/v1/concessoes", Acesso::Edicao, 200),
    ("post", "/api/v1/concessoes", Acesso::Direcao, 200),
    ("post", "/api/v1/concessoes/{id}/revogar", Acesso::Direcao, 200),
    ("get", "/api/v1/folha-rubricas", Acesso::Edicao, 200),
    ("put", "/api/v1/folha-rubricas", Acesso::Direcao, 409),
    ("get", "/api/v1/folha/{competencia}", Acesso::Edicao, 200),
    ("put", "/api/v1/folha/{competencia}/linhas/{vinculo_id}", Acesso::Edicao, 200),
    ("get", "/api/v1/folha/{competencia}/complemento", Acesso::Edicao, 200),
    // Sem fechamento na competência: a versão informada não é a vigente.
    ("put", "/api/v1/folha/{competencia}/complemento/{vinculo_id}", Acesso::Edicao, 409),
    ("get", "/api/v1/folha/{competencia}/atestados", Acesso::Edicao, 200),
    ("get", "/api/v1/folha/{competencia}/atestados.zip", Acesso::Edicao, 422),
    ("get", "/api/v1/paralelo/{competencia}", Acesso::Direcao, 200),
    ("post", "/api/v1/paralelo/{competencia}/arquivo", Acesso::Direcao, 422),
    ("put", "/api/v1/paralelo/{competencia}/colunas", Acesso::Direcao, 404),
    ("put", "/api/v1/paralelo/{competencia}/casamentos", Acesso::Direcao, 200),
    ("put", "/api/v1/paralelo/{competencia}/classificacoes", Acesso::Direcao, 200),
    ("get", "/api/v1/paralelo/{competencia}/diferencas.csv", Acesso::Direcao, 200),
    ("get", "/api/v1/documentos/{id}/sugestoes", Acesso::Edicao, 200),
    ("post", "/api/v1/documentos/{id}/classificar", Acesso::Edicao, 200),
    ("post", "/api/v1/documentos/{id}/fora-de-escopo", Acesso::Edicao, 200),
    ("post", "/api/v1/documentos/{id}/descartar", Acesso::Direcao, 200),
    ("post", "/api/v1/documentos/{id}/descartar-duplicata", Acesso::Edicao, 200),
    ("post", "/api/v1/documentos/{id}/manter-duplicata", Acesso::Edicao, 200),
    ("get", "/api/v1/documentos/{id}/paginas/{n}/arquivo", Acesso::Edicao, 200),
    ("post", "/api/v1/atestados", Acesso::Edicao, 201),
    ("get", "/api/v1/documento-palavras", Acesso::Edicao, 200),
    ("post", "/api/v1/documento-palavras", Acesso::Direcao, 201),
    ("patch", "/api/v1/documento-palavras/{id}", Acesso::Direcao, 200),
    ("delete", "/api/v1/documento-palavras/{id}", Acesso::Direcao, 204),
    // F1, fatia 4a: quadro de equipes (o movimento de líder é só da Direção; ver tests/escala.rs).
    ("get", "/api/v1/quadro", Acesso::Autenticado, 200),
    ("post", "/api/v1/quadro/movimentos", Acesso::Edicao, 201),
    // F1, fatia 4b: lote, exportação e mesclar.
    ("post", "/api/v1/lotes/previa", Acesso::Edicao, 200),
    ("post", "/api/v1/lotes", Acesso::Edicao, 200),
    ("post", "/api/v1/lotes/{id}/desfazer", Acesso::Edicao, 200),
    ("get", "/api/v1/pessoas/exportar", Acesso::Autenticado, 200),
    ("post", "/api/v1/pessoas/mesclar/previa", Acesso::Direcao, 200),
    ("post", "/api/v1/pessoas/mesclar", Acesso::Direcao, 200),
    // F2, fatia 1: grade de ocorrências, extras, fornecedores e parâmetros (Consulta só lê).
    ("get", "/api/v1/ocorrencias", Acesso::Autenticado, 200),
    ("post", "/api/v1/ocorrencias", Acesso::Edicao, 201),
    ("post", "/api/v1/ocorrencias/previa", Acesso::Edicao, 200),
    ("get", "/api/v1/ocorrencias/{id}", Acesso::Autenticado, 200),
    ("put", "/api/v1/ocorrencias/{id}", Acesso::Edicao, 200),
    ("post", "/api/v1/ocorrencias/{id}/excluir", Acesso::Edicao, 200),
    ("post", "/api/v1/ocorrencias/{id}/desfazer", Acesso::Edicao, 200),
    ("get", "/api/v1/ocorrencias/sugestoes", Acesso::Edicao, 200),
    ("post", "/api/v1/ocorrencias/colar/previa", Acesso::Edicao, 200),
    ("post", "/api/v1/ocorrencias/colar", Acesso::Edicao, 201),
    ("post", "/api/v1/ocorrencias/{id}/anexos", Acesso::Edicao, 201),
    ("get", "/api/v1/ocorrencias/atestados/anexos", Acesso::Edicao, 200),
    ("get", "/api/v1/ocorrencias/exportar", Acesso::Edicao, 200),
    ("get", "/api/v1/fornecedores", Acesso::Autenticado, 200),
    ("post", "/api/v1/fornecedores", Acesso::Edicao, 201),
    ("patch", "/api/v1/fornecedores/{id}", Acesso::Edicao, 200),
    ("get", "/api/v1/parametros", Acesso::Edicao, 200),
    ("put", "/api/v1/parametros/{chave}", Acesso::Direcao, 200),
    // F3, fatia 1: livro, extras e avulsos, benefícios do vínculo.
    ("get", "/api/v1/parametros/{chave}/impacto", Acesso::Edicao, 200),
    ("post", "/api/v1/vinculos/{id}/elegibilidade", Acesso::Edicao, 200),
    ("post", "/api/v1/lancamentos", Acesso::Direcao, 201),
    ("post", "/api/v1/lancamentos/{id}/estorno", Acesso::Direcao, 201),
    ("get", "/api/v1/extras", Acesso::Edicao, 200),
    ("post", "/api/v1/extras/quitacoes", Acesso::Direcao, 201),
    ("get", "/api/v1/pessoas/{id}/extrato", Acesso::Edicao, 200),
    ("get", "/api/v1/pessoas/{id}/extrato/exportar", Acesso::Edicao, 200),
    // F3, fatia 2: apuração de VA, VT e adiantamento.
    ("post", "/api/v1/apuracoes/{competencia}/calcular", Acesso::Direcao, 200),
    ("get", "/api/v1/apuracoes/{competencia}", Acesso::Edicao, 200),
    ("get", "/api/v1/apuracoes/{competencia}/exportar", Acesso::Edicao, 200),
    ("post", "/api/v1/apuracoes/itens/{id}/ajuste", Acesso::Direcao, 200),
    ("get", "/api/v1/pessoas/{id}/previsto", Acesso::Edicao, 200),
    ("get", "/api/v1/fechamentos/{competencia}", Acesso::Edicao, 200),
    ("post", "/api/v1/fechamentos/{competencia}/aprovar", Acesso::Direcao, 200),
    ("post", "/api/v1/fechamentos/{competencia}/ciente", Acesso::Direcao, 200),
    ("post", "/api/v1/fechamentos/{competencia}/enviado", Acesso::Direcao, 200),
    ("get", "/api/v1/fechamentos/{competencia}/deriva", Acesso::Edicao, 200),
    ("post", "/api/v1/fechamentos/{competencia}/retificar", Acesso::Direcao, 200),
    ("post", "/api/v1/fechamentos/{competencia}/levar", Acesso::Direcao, 200),
    ("get", "/api/v1/fechamentos/{competencia}/versoes/{versao}", Acesso::Edicao, 200),
    ("get", "/api/v1/compensacoes", Acesso::Edicao, 200),
    ("post", "/api/v1/compensacoes/{id}/lancar", Acesso::Direcao, 200),
    ("post", "/api/v1/compensacoes/{id}/dispensar", Acesso::Direcao, 200),
    // F2: usuário vinculado a uma pessoa.
    ("put", "/api/v1/usuarios/{id}/pessoa", Acesso::Direcao, 200),
    // D51: importação de ocorrências pelo modelo do ZERIS.
    ("post", "/api/v1/importacoes/ocorrencias", Acesso::Direcao, 201),
    ("get", "/api/v1/importacoes/ocorrencias/modelo.xlsx", Acesso::Direcao, 200),
    ("get", "/api/v1/importacoes/ocorrencias/modelo.csv", Acesso::Direcao, 200),
    ("get", "/api/v1/importacoes", Acesso::Direcao, 200),
    ("get", "/api/v1/importacoes/{id}", Acesso::Direcao, 200),
    ("put", "/api/v1/importacoes/{id}/decisoes", Acesso::Direcao, 200),
    ("post", "/api/v1/importacoes/{id}/aplicar", Acesso::Direcao, 200),
    ("post", "/api/v1/importacoes/{id}/cancelar", Acesso::Direcao, 200),
    ("get", "/api/v1/importacoes/{id}/relatorio.csv", Acesso::Direcao, 200),
    // F2, fatia 2: calendário e troca de plantão (a Consulta só vê).
    ("get", "/api/v1/escala/calendario", Acesso::Autenticado, 200),
    ("post", "/api/v1/escala/trocas/previa", Acesso::Edicao, 200),
    ("post", "/api/v1/escala/trocas", Acesso::Edicao, 201),
];

/// Categoria `Certificado` (classe `geral`) da migração 0007.
const CATEGORIA_GERAL: &str = "01a25104-d18d-700d-800d-00000000000d";
/// Tipo `Férias` (classe `geral`) da migração 0007.
const TIPO_FERIAS: &str = "01a25104-d180-7000-8000-000000000000";
/// Tipo `Falta` (classe `geral`) da migração 0011.
const TIPO_FALTA: &str = "01a25104-d198-7018-8018-000000000018";
/// Tipo `Atestado` (classe `saude`) da migração 0009.
const TIPO_ATESTADO: &str = "01a25104-d192-7012-8012-000000000012";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Persona {
    Anonimo,
    Direcao,
    Administrativo,
    Consulta,
    /// Direção com troca de senha pendente (conta criada pelo terminal).
    TrocaPendente,
}

const PERSONAS: [Persona; 5] =
    [Persona::Anonimo, Persona::Direcao, Persona::Administrativo, Persona::Consulta, Persona::TrocaPendente];

impl Persona {
    fn login(self) -> Option<&'static str> {
        match self {
            Persona::Anonimo => None,
            Persona::Direcao => Some("direcao"),
            Persona::Administrativo => Some("administrativo"),
            Persona::Consulta => Some("consulta"),
            Persona::TrocaPendente => Some("pendente"),
        }
    }
}

fn esperado(acesso: Acesso, ok: u16, p: Persona) -> u16 {
    match (acesso, p) {
        (Acesso::Publico, _) => ok,
        (_, Persona::Anonimo) => 401,
        (Acesso::Sessao, _) => ok,
        (_, Persona::TrocaPendente) => 403,
        (Acesso::Autenticado, _) => ok,
        (Acesso::Edicao, Persona::Direcao | Persona::Administrativo) => ok,
        (Acesso::Edicao, _) => 403,
        (Acesso::Direcao, Persona::Direcao) => ok,
        (Acesso::Direcao, _) => 403,
    }
}

/// Operações do contrato versionado (gerado do código), como `(método, caminho)`.
fn operacoes_do_contrato() -> BTreeSet<(String, String)> {
    let contrato: Value = serde_json::from_str(&zeris_servidor::api::json()).unwrap();
    let mut ops = BTreeSet::new();
    for (caminho, item) in contrato["paths"].as_object().unwrap() {
        for metodo in item.as_object().unwrap().keys() {
            if ["get", "post", "put", "patch", "delete", "head", "options"].contains(&metodo.as_str()) {
                ops.insert((metodo.clone(), caminho.clone()));
            }
        }
    }
    ops
}

#[test]
fn toda_rota_do_contrato_esta_na_matriz() {
    let contrato = operacoes_do_contrato();
    let matriz: BTreeSet<(String, String)> =
        MATRIZ.iter().map(|(m, c, _, _)| (m.to_string(), c.to_string())).collect();
    let sem_entrada: Vec<_> = contrato.difference(&matriz).collect();
    let fantasmas: Vec<_> = matriz.difference(&contrato).collect();
    assert!(sem_entrada.is_empty(), "rotas do contrato sem entrada na matriz papel × rota: {sem_entrada:?}");
    assert!(fantasmas.is_empty(), "a matriz cita rotas que não existem no contrato: {fantasmas:?}");
    assert_eq!(MATRIZ.len(), matriz.len(), "entrada repetida na matriz");
}

struct Ambiente {
    _dir: tempfile::TempDir,
    estado: Estado,
    alvo_id: String,
    /// Pessoa e cargo sintéticos, criados uma vez.
    pessoa_id: String,
    cargo_id: String,
}

fn ambiente() -> Ambiente {
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::para_dir(dir.path());
    config.cookie_seguro = false;
    let banco = Banco::abrir(&config.caminho_banco()).unwrap();
    banco.com_conexao_escrita(|c| migracoes::migrar(c, &config.dir_snapshots())).unwrap();
    let alvo_id = banco
        .escrever_sync(|tx| {
            let criar = |login: &str, papel: Papel, trocar_senha: bool| {
                auth::criar_usuario(
                    tx,
                    auth::NovoUsuario { login, nome: "Pessoa Sintética", papel, senha: SENHA, trocar_senha },
                    auth::Autor::Nenhum,
                    "teste",
                    None,
                )
            };
            criar("direcao", Papel::Direcao, false)?;
            criar("administrativo", Papel::Administrativo, false)?;
            criar("consulta", Papel::Consulta, false)?;
            criar("pendente", Papel::Direcao, true)?;
            criar("alvo", Papel::Consulta, false)
        })
        .unwrap();
    let blobs =
        ArmazemBlobs::abrir(&config.dir_blobs(), &config.dir_tmp(), config.limite_upload_bytes).unwrap();
    // O alvo já tem foto, para a leitura responder 200.
    let blob = blobs.gravar(foto::processar(&png_sintetico()).unwrap().as_slice()).unwrap();
    banco.escrever_sync(|tx| foto::definir(tx, &alvo_id, &blob)).unwrap();
    let (pessoa_id, cargo_id) = banco
        .escrever_sync(|tx| {
            let direcao = contas::usuario_por_login(tx, "direcao")?;
            let cargo = cadastros::criar_cargo(
                tx,
                &direcao,
                &serde_json::from_value(json!({ "nome": "Cargo Sintético" })).unwrap(),
            )?;
            let p = pessoas::criar(tx, &direcao, &nova_pessoa("Pessoa Matriz", &cargo), "teste")?;
            let cpf = zeris_dominio::Cpf::de_base([3, 1, 4, 1, 5, 9, 2, 6, 5]).unwrap();
            tx.execute("UPDATE pessoa SET cpf = ?1 WHERE id = ?2", [cpf.digitos(), &p.id])?;
            Ok((p.id, cargo))
        })
        .unwrap();
    let mut estado = Estado::novo(banco, blobs, config);
    // Nunca chama o ViaCEP de verdade.
    estado.cep = std::sync::Arc::new(zeris_servidor::cep::ServicoCep::novo(std::sync::Arc::new(CepFalso)));
    Ambiente { _dir: dir, estado, alvo_id, pessoa_id, cargo_id }
}

struct CepFalso;

impl zeris_servidor::cep::ClienteCep for CepFalso {
    fn consultar(
        &self,
        _cep: &str,
    ) -> Result<Option<zeris_servidor::cep::RespostaViaCep>, zeris_servidor::cep::Indisponivel> {
        Ok(Some(zeris_servidor::cep::RespostaViaCep { uf: "ES".into(), ..Default::default() }))
    }
}

fn nova_pessoa(nome: &str, cargo: &str) -> pessoas::NovaPessoa {
    serde_json::from_value(
        json!({ "nome": nome, "tipo": "informal", "inicio": "2026-01-01", "cargo_id": cargo }),
    )
    .unwrap()
}

/// Executa no banco como a Direção.
fn como_direcao<T>(a: &Ambiente, f: impl FnOnce(&rusqlite::Transaction<'_>, &str) -> Result<T, Erro>) -> T {
    a.estado
        .banco
        .escrever_sync(|tx| {
            let direcao = contas::usuario_por_login(tx, "direcao")?;
            f(tx, &direcao)
        })
        .unwrap()
}

/// Até onde levar a competência sintética da matriz.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd)]
enum Etapa {
    Calculada,
    Aprovada,
    Enviada,
    /// Aprovada e com deriva (o item deixou de valer).
    ComDeriva,
}

/// Competência própria da chamada `n` (um mês por chamada, a partir de 2100), com um vínculo que recebe adiantamento
/// (sem salário: pendência, com valor manual). Devolve `(competência, vínculo, chave de uma
/// pendência, assinatura da deriva)`.
fn competencia_sintetica(a: &Ambiente, n: usize, etapa: Etapa) -> (String, String, String, String) {
    let (_, vinculo) = vinculo_novo(a, n);
    let comp = format!("{}-{:02}", 2100 + n / 12, n % 12 + 1);
    como_direcao(a, |tx, d| {
        let mudou = tx
            .execute("UPDATE vinculo_elegibilidade SET adiantamento = 1 WHERE vinculo_id = ?1", [&vinculo])?;
        if mudou == 0 {
            tx.execute(
                "INSERT INTO vinculo_elegibilidade (id, vinculo_id, inicio, va, vt, adiantamento)
                 VALUES (?1, ?2, '2026-01-01', 0, 0, 1)",
                rusqlite::params![zeris_servidor::relogio::novo_id(), vinculo],
            )?;
        }
        let c = apuracao::competencia(&comp)?;
        apuracao::calcular(tx, d, c)?;
        // Valor manual em todo item sem valor (as outras pessoas da matriz não têm escala).
        let sem_valor: Vec<(String, i64)> = {
            let mut stmt = tx.prepare(
                "SELECT id, versao FROM apuracao_item WHERE competencia = ?1 AND valor_final IS NULL",
            )?;
            stmt.query_map([&comp], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?
        };
        for (item, versao) in sem_valor {
            let ajuste: apuracao::PedidoAjuste = serde_json::from_value(
                json!({ "valor_centavos": 100, "motivo": "Teste da matriz", "versao": versao }),
            )
            .unwrap();
            apuracao::ajustar(tx, d, &item, &ajuste)?;
        }
        let chave =
            fechamento::fechamento(tx, c)?.pendencias.first().map(|p| p.chave.clone()).unwrap_or_default();
        if etapa >= Etapa::Aprovada {
            fechamento::aprovar(tx, d, c)?;
        }
        if etapa == Etapa::Enviada {
            let data = zeris_dominio::formatar_data(zeris_servidor::relogio::hoje());
            fechamento::marcar_enviado(tx, d, c, &serde_json::from_value(json!({ "data": data })).unwrap())?;
        }
        if etapa == Etapa::ComDeriva {
            tx.execute(
                "UPDATE vinculo_elegibilidade SET adiantamento = 0 WHERE vinculo_id = ?1",
                [&vinculo],
            )?;
        }
        let assinatura = fechamento::deriva(tx, c)?.assinatura;
        Ok((comp.clone(), vinculo.clone(), chave, assinatura))
    })
}

/// Pessoa nova com vínculo informal aberto desde 01/01/2026: `(pessoa, vínculo)`.
fn vinculo_novo(a: &Ambiente, n: usize) -> (String, String) {
    let cargo = a.cargo_id.clone();
    como_direcao(a, |tx, d| {
        let c = pessoas::criar(tx, d, &nova_pessoa(&format!("Pessoa Exemplo {n}"), &cargo), "teste")?;
        Ok((c.id, c.vinculo_id))
    })
}

fn cargo_novo(a: &Ambiente, n: usize) -> String {
    como_direcao(a, |tx, d| {
        cadastros::criar_cargo(
            tx,
            d,
            &serde_json::from_value(json!({ "nome": format!("Cargo Novo {n}") })).unwrap(),
        )
    })
}

fn equipe_nova(a: &Ambiente, n: usize) -> String {
    como_direcao(a, |tx, d| {
        cadastros::criar_equipe(
            tx,
            d,
            &serde_json::from_value(json!({
                "codigo": format!("EQ{n}"), "turno": "D", "hora_inicio": "07:00", "hora_fim": "19:00",
                "ancora": "2026-01-01",
            }))
            .unwrap(),
        )
    })
}

/// Duas pessoas novas na mesma equipe nova (12x36 desde 01/01/2026): A cede o primeiro dia dela
/// em março a B. Cada chamada usa pessoas novas.
fn troca_nova(a: &Ambiente, n: usize) -> Value {
    let equipe = equipe_nova(a, n);
    let cargo = a.cargo_id.clone();
    let (pa, pb) = como_direcao(a, |tx, d| {
        let mut ids = Vec::new();
        for k in ["A", "B"] {
            let nova: pessoas::NovaPessoa = serde_json::from_value(json!({
                "nome": format!("Pessoa Troca {k} {n}"), "tipo": "informal", "inicio": "2026-01-01",
                "cargo_id": cargo, "tipo_escala": "plantao_12x36", "equipe_id": equipe,
            }))
            .unwrap();
            ids.push(pessoas::criar(tx, d, &nova, "teste")?.id);
        }
        Ok((ids[0].clone(), ids[1].clone()))
    });
    // Âncora 01/01/2026 (ver `equipe_nova`): trabalha nos dias com distância par; 01/03 é dia 59.
    json!({ "pessoa_a": pa, "dia_x": "2026-03-02", "pessoa_b": pb })
}

/// XLSX sintético diferente a cada chamada.
fn planilha_matriz(n: usize) -> Vec<u8> {
    let inicio = time::Date::from_calendar_date(2026, time::Month::March, 1).unwrap();
    importacao_ocorrencias::arquivo_sintetico(&[&format!("Pessoa Planilha {n}")], inicio, false).unwrap()
}

/// Importação já analisada, com uma falta da pessoa da matriz (sem pendências).
fn importacao_nova(a: &Ambiente, n: usize) -> String {
    let csv = format!("Pessoa;Tipo;Início\nPessoa Matriz;Falta;{:02}/03/2026\n", 1 + n % 28);
    let arquivo = importacao_ocorrencias::ler_arquivo(csv.as_bytes()).unwrap();
    let sha = format!("{n:064x}");
    como_direcao(a, |tx, d| {
        Ok(importacao_ocorrencias::enviar(tx, d, &sha, 1, Some("matriz.csv"), &arquivo)?.0)
    })
}

/// PDF mínimo gerado na hora (só o cabeçalho conta para o tipo); `n` muda o conteúdo.
fn pdf_sintetico(n: usize) -> Vec<u8> {
    format!("%PDF-1.4\n% documento sintetico {n}\n%%EOF\n").into_bytes()
}

/// Grava um PDF e o reserva para todos os logins (a chamada pode vir de qualquer papel).
fn arquivo_reservado(a: &Ambiente, n: usize) -> String {
    let blob = a.estado.blobs.gravar(pdf_sintetico(n).as_slice()).unwrap();
    let sha = blob.sha256.clone();
    a.estado
        .banco
        .escrever_sync(move |tx| {
            for login in ["direcao", "administrativo", "consulta", "pendente"] {
                let id = contas::usuario_por_login(tx, login)?;
                documentos::registrar_envio(tx, &id, vis_total(), &blob)?;
            }
            Ok(())
        })
        .unwrap();
    sha
}

/// Usuário da sessão da chamada; sem sessão (anônimo), a Direção.
fn autor_da_sessao(a: &Ambiente, sessao_id: &str) -> String {
    let sessao = sessao_id.to_string();
    como_direcao(a, move |tx, d| {
        let u: Option<String> =
            tx.query_row("SELECT usuario_id FROM sessao WHERE id = ?1", [&sessao], |r| r.get(0)).ok();
        Ok(u.unwrap_or_else(|| d.to_string()))
    })
}

/// Falta em 03/03/2026 numa pessoa nova, lançada por `autor`.
fn falta_nova(a: &Ambiente, n: usize, autor: &str) -> String {
    let (pessoa, _) = vinculo_novo(a, n);
    let autor = autor.to_string();
    a.estado
        .banco
        .escrever_sync(move |tx| {
            let o = serde_json::from_value(
                json!({ "pessoa_id": pessoa, "tipo_id": TIPO_FALTA, "inicio": "2026-03-03" }),
            )
            .unwrap();
            Ok(ocorrencias::criar_ocorrencia(tx, &autor, vis_total(), None, &o)?.id)
        })
        .unwrap()
}

/// Atestado de 06 a 07/04/2026 numa pessoa nova, sem anexo.
fn atestado_novo(a: &Ambiente, n: usize) -> String {
    let (pessoa, _) = vinculo_novo(a, n);
    como_direcao(a, |tx, d| {
        let o = serde_json::from_value(
            json!({ "pessoa_id": pessoa, "tipo_id": TIPO_ATESTADO, "inicio": "2026-04-06", "fim": "2026-04-07" }),
        )
        .unwrap();
        Ok(ocorrencias::criar_ocorrencia(tx, d, vis_total(), None, &o)?.id)
    })
}

fn vis_total() -> pessoas::Visibilidade {
    pessoas::Visibilidade::de(Papel::Direcao)
}

/// Documento `geral` novo na pessoa da matriz, ligado (ou não) ao vínculo dela:
/// `(documento, ligação)`.
fn documento_novo(a: &Ambiente, n: usize, ligado: bool) -> (String, Option<String>) {
    let sha = arquivo_reservado(a, n);
    let pessoa = a.pessoa_id.clone();
    como_direcao(a, |tx, d| {
        let vinculo: String =
            tx.query_row("SELECT id FROM vinculo WHERE pessoa_id = ?1", [&pessoa], |r| r.get(0))?;
        let ligacoes =
            if ligado { json!([{ "alvo_tipo": "vinculo", "alvo_id": vinculo }]) } else { json!([]) };
        let novo: documentos::NovoDocumento = serde_json::from_value(json!({
            "categoria_id": CATEGORIA_GERAL, "titulo": format!("Documento {n}"), "arquivo_sha256": sha,
            "ligacoes": ligacoes,
        }))
        .unwrap();
        let id = documentos::criar(tx, d, vis_total(), &pessoa, &novo, None)?.id;
        let lig: Option<String> = tx
            .query_row("SELECT id FROM documento_ligacao WHERE documento_id = ?1", [&id], |r| r.get(0))
            .ok();
        Ok((id, lig))
    })
}

/// Documento "a classificar" com o PDF sintético `n` (o mesmo arquivo de `documento_novo(a, n)`
/// vira duplicata).
fn a_classificar_novo(a: &Ambiente, n: usize) -> String {
    let sha = arquivo_reservado(a, n);
    como_direcao(a, |tx, d| {
        let novo: triagem::NovoAClassificar = serde_json::from_value(
            json!({ "arquivo_sha256": sha, "nome_original": format!("enviado_{n}.pdf") }),
        )
        .unwrap();
        Ok(triagem::criar(tx, d, vis_total(), &novo, None)?.id)
    })
}

/// PNG de uma cor que depende de `n`, reservado para todos os logins.
fn png_reservado(a: &Ambiente, n: usize) -> String {
    let mut saida = std::io::Cursor::new(Vec::new());
    let cor = [(n % 251) as u8, (n / 251 % 251) as u8, 77];
    image::RgbImage::from_pixel(4, 4, image::Rgb(cor)).write_to(&mut saida, image::ImageFormat::Png).unwrap();
    let blob = a.estado.blobs.gravar(saida.into_inner().as_slice()).unwrap();
    let sha = blob.sha256.clone();
    a.estado
        .banco
        .escrever_sync(move |tx| {
            for login in ["direcao", "administrativo", "consulta", "pendente"] {
                let id = contas::usuario_por_login(tx, login)?;
                documentos::registrar_envio(tx, &id, vis_total(), &blob)?;
            }
            Ok(())
        })
        .unwrap();
    sha
}

fn palavra_nova(a: &Ambiente, n: usize) -> String {
    como_direcao(a, |tx, d| {
        let p: triagem::NovaPalavraChave = serde_json::from_value(
            json!({ "palavra": format!("matriz{n}"), "categoria_id": CATEGORIA_GERAL }),
        )
        .unwrap();
        triagem::criar_palavra(tx, d, &p)
    })
}

fn versao_de(a: &Ambiente, tabela: &'static str, id: &str) -> i64 {
    let id = id.to_string();
    a.estado
        .banco
        .ler_sync(move |c| {
            Ok(c.query_row(&format!("SELECT versao FROM {tabela} WHERE id = ?1"), [&id], |r| r.get(0))?)
        })
        .unwrap()
}

/// Vínculo novo com experiência de 45 dias desde a admissão.
fn vinculo_com_experiencia(a: &Ambiente, n: usize) -> String {
    let (_, vinculo) = vinculo_novo(a, n);
    como_direcao(a, |tx, d| {
        let e: ficha::DadosExperiencia =
            serde_json::from_value(json!({ "inicio": "2026-01-01", "duracao_dias": 45 })).unwrap();
        ficha::definir_experiencia(tx, d, &vinculo, &e)
    });
    vinculo
}

/// PNG gerado na hora: um quadrado de uma cor só.
fn png_sintetico() -> Vec<u8> {
    let mut saida = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(8, 8, image::Rgb([30, 120, 130]))
        .write_to(&mut saida, image::ImageFormat::Png)
        .unwrap();
    saida.into_inner()
}

/// Sessão nova para o login, aberta direto no banco: `(cookie, id da sessão)`.
fn sessao_nova(a: &Ambiente, login: &str) -> (String, String) {
    let login = login.to_string();
    let s = a
        .estado
        .banco
        .escrever_sync(move |tx| {
            // A troca pendente é restaurada a cada chamada (a rota de troca de senha a desfaz).
            tx.execute("UPDATE usuario SET trocar_senha = (login = 'pendente') WHERE login = ?1", [&login])?;
            let id = contas::usuario_por_login(tx, &login)?;
            auth::abrir_sessao(tx, &id, "matriz", Duration::from_secs(3600))
        })
        .unwrap();
    (format!("zeris_sessao={}", s.token), s.sessao_id)
}

fn convite_novo(a: &Ambiente) -> contas::LinkGerado {
    a.estado
        .banco
        .escrever_sync(|tx| {
            let autor = contas::usuario_por_login(tx, "direcao")?;
            contas::criar_convite(tx, &autor, "Pessoa Convidada", Papel::Consulta)
        })
        .unwrap()
}

/// Caminho concreto e corpo válido para a operação; `sessao_id` é o da sessão da própria chamada.
fn preparar(a: &Ambiente, metodo: &str, caminho: &str, sessao_id: &str, n: usize) -> (String, Option<Value>) {
    let alvo = &a.alvo_id;
    match (metodo, caminho) {
        ("post", "/api/v1/sessao") => {
            (caminho.into(), Some(json!({ "login": "alvo", "senha": SENHA, "dispositivo": "matriz" })))
        }
        ("post", "/api/v1/eu/senha") => (
            caminho.into(),
            Some(json!({ "senha_atual": SENHA, "senha_nova": format!("senha-nova-{n}-sintetica") })),
        ),
        ("delete", "/api/v1/eu/sessoes/{id}") => (format!("/api/v1/eu/sessoes/{sessao_id}"), None),
        ("patch", "/api/v1/eu/preferencias") => (caminho.into(), Some(json!({ "tema": "claro" }))),
        ("post", "/api/v1/instalacao") => (
            caminho.into(),
            Some(
                json!({ "nome_instituicao": "Instituição Sintética", "nome": "Pessoa Sintética", "login": format!("inst{n}"), "senha": SENHA }),
            ),
        ),
        ("patch", "/api/v1/instalacao") => {
            (caminho.into(), Some(json!({ "nome_instituicao": "Instituição Sintética" })))
        }
        ("post", "/api/v1/convites/consultar") => {
            (caminho.into(), Some(json!({ "token": convite_novo(a).token })))
        }
        ("post", "/api/v1/convites/aceitar") => (
            caminho.into(),
            Some(json!({ "token": convite_novo(a).token, "login": format!("convidada{n}"), "senha": SENHA })),
        ),
        ("post", "/api/v1/convites") => {
            (caminho.into(), Some(json!({ "nome": "Pessoa Convidada", "papel": "consulta" })))
        }
        ("delete", "/api/v1/convites/{id}") => (format!("/api/v1/convites/{}", convite_novo(a).id), None),
        ("patch", "/api/v1/usuarios/{id}") => {
            (format!("/api/v1/usuarios/{alvo}"), Some(json!({ "nome": "Alvo Sintético" })))
        }
        ("post", "/api/v1/usuarios/{id}/redefinicao") => {
            (format!("/api/v1/usuarios/{alvo}/redefinicao"), None)
        }
        ("get", "/api/v1/usuarios/{id}/sessoes") => (format!("/api/v1/usuarios/{alvo}/sessoes"), None),
        ("delete", "/api/v1/usuarios/{id}/sessoes/{sid}") => {
            let (_, sid) = sessao_nova(a, "alvo");
            (format!("/api/v1/usuarios/{alvo}/sessoes/{sid}"), None)
        }
        ("get", "/api/v1/usuarios/{id}/foto") => (format!("/api/v1/usuarios/{alvo}/foto"), None),
        ("post", "/api/v1/pessoas") => (
            caminho.into(),
            Some(
                json!({ "nome": format!("Pessoa Nova {n}"), "tipo": "informal", "inicio": "2026-01-01", "cargo_id": a.cargo_id }),
            ),
        ),
        ("post", "/api/v1/pessoas/readmissao/busca") => (caminho.into(), Some(json!({ "busca": "exemplo" }))),
        ("get", "/api/v1/pessoas/{id}") => (format!("/api/v1/pessoas/{}", a.pessoa_id), None),
        ("patch", "/api/v1/pessoas/{id}") => {
            let id = a.pessoa_id.clone();
            let versao: i64 = a
                .estado
                .banco
                .ler_sync(move |c| {
                    Ok(c.query_row("SELECT versao FROM pessoa WHERE id = ?1", [&id], |r| r.get(0))?)
                })
                .unwrap();
            (
                format!("/api/v1/pessoas/{}", a.pessoa_id),
                Some(json!({ "campo": "apelido", "valor": format!("Apelido {n}"), "versao": versao })),
            )
        }
        ("post", "/api/v1/pessoas/{id}/revelar") => {
            (format!("/api/v1/pessoas/{}/revelar", a.pessoa_id), Some(json!({ "campo": "cpf" })))
        }
        ("post", "/api/v1/pessoas/{id}/readmitir") => {
            let (pessoa, vinculo) = vinculo_novo(a, n);
            como_direcao(a, |tx, d| {
                let fim: pessoas::Desligamento =
                    serde_json::from_value(json!({ "data": "2026-02-28", "motivo": "fim de contrato" }))
                        .unwrap();
                pessoas::desligar(tx, d, &vinculo, &fim, "teste")
            });
            (
                format!("/api/v1/pessoas/{pessoa}/readmitir"),
                Some(json!({ "tipo": "informal", "inicio": "2026-06-01", "cargo_id": a.cargo_id })),
            )
        }
        ("post", "/api/v1/vinculos/{id}/desligar") => (
            format!("/api/v1/vinculos/{}/desligar", vinculo_novo(a, n).1),
            Some(json!({ "data": "2026-03-31", "motivo": "pedido de demissão" })),
        ),
        ("post", "/api/v1/vinculos/{id}/admissao") => (
            format!("/api/v1/vinculos/{}/admissao", vinculo_novo(a, n).1),
            Some(json!({ "inicio": "2025-06-01", "versao": 1 })),
        ),
        ("post", "/api/v1/vinculos/{id}/cargo") => (
            format!("/api/v1/vinculos/{}/cargo", vinculo_novo(a, n).1),
            Some(json!({ "valor": cargo_novo(a, n), "a_partir_de": "2026-03-01", "tipo": "mudanca" })),
        ),
        ("post", "/api/v1/vinculos/{id}/escala") => (
            format!("/api/v1/vinculos/{}/escala", vinculo_novo(a, n).1),
            Some(
                json!({ "valor": { "tipo": "jornada_programada" }, "a_partir_de": "2026-03-01", "tipo": "mudanca" }),
            ),
        ),
        ("post", "/api/v1/vinculos/{id}/salario") => (
            format!("/api/v1/vinculos/{}/salario", vinculo_novo(a, n).1),
            Some(json!({ "valor": 250_000, "a_partir_de": "2026-02-01", "tipo": "mudanca" })),
        ),
        ("post", "/api/v1/vinculos/{id}/cargo/periodo") => (
            format!("/api/v1/vinculos/{}/cargo/periodo", vinculo_novo(a, n).1),
            Some(json!({ "valor": cargo_novo(a, n), "inicio": "2026-02-01", "fim": "2026-02-28" })),
        ),
        ("post", "/api/v1/vinculos/{id}/escala/periodo") => (
            format!("/api/v1/vinculos/{}/escala/periodo", vinculo_novo(a, n).1),
            Some(
                json!({ "valor": { "tipo": "jornada_programada" }, "inicio": "2026-02-01", "fim": "2026-02-28" }),
            ),
        ),
        ("post", "/api/v1/vinculos/{id}/departamento/periodo") => {
            let (_, vinculo) = vinculo_novo(a, n);
            let dep = como_direcao(a, |tx, d| {
                cadastros::criar_departamento(
                    tx,
                    d,
                    &serde_json::from_value(json!({ "nome": format!("Departamento Período {n}") })).unwrap(),
                )
            });
            (
                format!("/api/v1/vinculos/{vinculo}/departamento/periodo"),
                Some(json!({ "valor": dep, "inicio": "2026-02-01", "fim": "2026-02-28" })),
            )
        }
        ("post", "/api/v1/vinculos/{id}/salario/periodo") => (
            format!("/api/v1/vinculos/{}/salario/periodo", vinculo_novo(a, n).1),
            Some(
                json!({ "valor": 250_000, "inicio": "2026-02-01", "fim": "2026-02-28", "motivo": "histórico" }),
            ),
        ),
        ("patch", "/api/v1/vigencias/{tabela}/{id}") => {
            let (_, vinculo) = vinculo_novo(a, n);
            let outro = cargo_novo(a, n);
            let linha: String = como_direcao(a, |tx, d| {
                let como = pessoas::ComoAlterar {
                    a_partir_de: "2026-03-01",
                    tipo: pessoas::TipoAlteracao::Mudanca,
                    motivo: None,
                    versao_vista: None,
                };
                pessoas::alterar_serie_vinculo(
                    tx,
                    d,
                    &vinculo,
                    pessoas::ValorVinculo::Cargo(Some((outro, false))),
                    como,
                )?;
                Ok(tx.query_row(
                    "SELECT id FROM vinculo_cargo WHERE vinculo_id = ?1 AND inicio = '2026-03-01'",
                    [&vinculo],
                    |r| r.get(0),
                )?)
            });
            (format!("/api/v1/vigencias/vinculo_cargo/{linha}"), Some(json!({ "inicio": "2026-02-15" })))
        }
        ("delete", "/api/v1/vigencias/{tabela}/{id}") => {
            let (_, vinculo) = vinculo_novo(a, n);
            let outro = cargo_novo(a, n);
            let linha: String = como_direcao(a, |tx, d| {
                let como = pessoas::ComoAlterar {
                    a_partir_de: "2026-03-01",
                    tipo: pessoas::TipoAlteracao::Mudanca,
                    motivo: None,
                    versao_vista: None,
                };
                pessoas::alterar_serie_vinculo(
                    tx,
                    d,
                    &vinculo,
                    pessoas::ValorVinculo::Cargo(Some((outro, false))),
                    como,
                )?;
                Ok(tx.query_row(
                    "SELECT id FROM vinculo_cargo WHERE vinculo_id = ?1 AND inicio = '2026-03-01'",
                    [&vinculo],
                    |r| r.get(0),
                )?)
            });
            (format!("/api/v1/vigencias/vinculo_cargo/{linha}?lacuna=anterior"), None)
        }
        ("delete", "/api/v1/vinculos/{id}") => {
            let (pessoa, primeiro) = vinculo_novo(a, n);
            let cargo = a.cargo_id.clone();
            let segundo: String = como_direcao(a, |tx, d| {
                let fim = pessoas::Desligamento {
                    data: Some("2026-01-31".into()),
                    desconhecida: false,
                    motivo: None,
                    ultima_informacao: None,
                };
                pessoas::desligar(tx, d, &primeiro, &fim, "teste")?;
                let r: pessoas::Readmissao = serde_json::from_value(
                    json!({ "tipo": "informal", "inicio": "2026-03-01", "cargo_id": cargo }),
                )
                .unwrap();
                Ok(pessoas::readmitir(tx, d, &pessoa, &r, "teste")?.vinculo_id)
            });
            (format!("/api/v1/vinculos/{segundo}"), None)
        }
        ("put", "/api/v1/vinculos/{id}/cargo") => (
            format!("/api/v1/vinculos/{}/cargo", vinculo_novo(a, n).1),
            Some(json!({ "linhas": [{ "inicio": "2026-01-01", "valor": { "cargo_id": a.cargo_id } }] })),
        ),
        ("put", "/api/v1/vinculos/{id}/escala") => (
            format!("/api/v1/vinculos/{}/escala", vinculo_novo(a, n).1),
            Some(
                json!({ "linhas": [{ "inicio": "2026-01-01", "valor": { "tipo_escala": "jornada_programada" } }] }),
            ),
        ),
        ("put", "/api/v1/vinculos/{id}/salario") => (
            format!("/api/v1/vinculos/{}/salario", vinculo_novo(a, n).1),
            Some(json!({
                "linhas": [{ "inicio": "2026-02-01", "valor": { "salario_centavos": 250_000 } }],
                "motivo": "histórico"
            })),
        ),
        ("put", "/api/v1/vinculos/{id}/departamento") => {
            let (_, vinculo) = vinculo_novo(a, n);
            let dep = como_direcao(a, |tx, d| {
                cadastros::criar_departamento(
                    tx,
                    d,
                    &serde_json::from_value(json!({ "nome": format!("Departamento Lista {n}") })).unwrap(),
                )
            });
            (
                format!("/api/v1/vinculos/{vinculo}/departamento"),
                Some(json!({ "linhas": [{ "inicio": "2026-01-01", "valor": { "departamento_id": dep } }] })),
            )
        }
        ("put", "/api/v1/vinculos/{id}/elegibilidade") => (
            format!("/api/v1/vinculos/{}/elegibilidade", vinculo_novo(a, n).1),
            Some(json!({
                "linhas": [{ "inicio": "2026-01-01", "valor": { "elegibilidade": { "va": true, "vt": false, "adiantamento": false } } }]
            })),
        ),
        ("post", "/api/v1/cargos") => (caminho.into(), Some(json!({ "nome": format!("Cargo Criado {n}") }))),
        ("patch", "/api/v1/cargos/{id}") => (
            format!("/api/v1/cargos/{}", cargo_novo(a, n)),
            Some(json!({ "nome": format!("Cargo Renomeado {n}") })),
        ),
        ("post", "/api/v1/cargos/{id}/salario") => (
            format!("/api/v1/cargos/{}/salario", cargo_novo(a, n)),
            Some(json!({ "valor": 180_000, "a_partir_de": "2026-01-01", "tipo": "mudanca" })),
        ),
        ("post", "/api/v1/equipes") => (
            caminho.into(),
            Some(
                json!({ "codigo": format!("NOVA{n}"), "turno": "N", "hora_inicio": "19:00", "hora_fim": "07:00", "ancora": "2026-01-02" }),
            ),
        ),
        ("patch", "/api/v1/equipes/{id}") => {
            (format!("/api/v1/equipes/{}", equipe_nova(a, n)), Some(json!({ "nome": format!("Equipe {n}") })))
        }
        ("post", "/api/v1/equipes/{id}/ancora") => (
            format!("/api/v1/equipes/{}/ancora", equipe_nova(a, n)),
            Some(json!({ "valor": "2026-01-02", "a_partir_de": "2026-03-01", "tipo": "mudanca" })),
        ),
        // ---------- F1, fatia 2 ----------
        ("post", "/api/v1/equipes/{id}/lider") => (
            format!("/api/v1/equipes/{}/lider", equipe_nova(a, n)),
            Some(json!({ "pessoa_id": a.pessoa_id, "a_partir_de": "2026-03-01", "tipo": "mudanca" })),
        ),
        ("post", "/api/v1/quadro/movimentos") => {
            let (_, vinculo) = vinculo_novo(a, n);
            (
                caminho.into(),
                Some(
                    json!({ "acao": "escala", "vinculo_id": vinculo, "a_partir_de": "2026-03-01", "tipo": "mudanca",
                             "valor": { "tipo": "plantao_12x36", "equipe_id": equipe_nova(a, n) } }),
                ),
            )
        }
        ("post", "/api/v1/lotes/previa") => {
            let (pessoa, _) = vinculo_novo(a, n);
            let alteracao = json!({ "campo": "pessoa", "nome": "nacionalidade", "valor": "Brasileira" });
            (caminho.into(), Some(json!({ "alteracao": alteracao, "alvos": [pessoa] })))
        }
        ("post", "/api/v1/lotes") => {
            let (pessoa, _) = vinculo_novo(a, n);
            let alteracao = json!({ "campo": "pessoa", "nome": "nacionalidade", "valor": "Brasileira" });
            (
                caminho.into(),
                Some(json!({ "alteracao": alteracao, "itens": [{ "id": pessoa, "versao": 0 }] })),
            )
        }
        ("post", "/api/v1/lotes/{id}/desfazer") => {
            let (pessoa, _) = vinculo_novo(a, n);
            let lote = como_direcao(a, |tx, d| {
                let p = serde_json::from_value(json!({
                    "alteracao": { "campo": "pessoa", "nome": "nacionalidade", "valor": "Brasileira" },
                    "itens": [{ "id": pessoa, "versao": 0 }],
                }))
                .unwrap();
                lote::aplicar(tx, d, Papel::Direcao, &p)
            });
            (format!("/api/v1/lotes/{}/desfazer", lote.lote_id.unwrap()), None)
        }
        ("post", "/api/v1/pessoas/mesclar/previa" | "/api/v1/pessoas/mesclar") => {
            let cargo = a.cargo_id.clone();
            let (s, d) = como_direcao(a, |tx, u| {
                let antiga =
                    pessoas::criar(tx, u, &nova_pessoa(&format!("Mescla Antiga {n}"), &cargo), "teste")?;
                pessoas::desligar(
                    tx,
                    u,
                    &antiga.vinculo_id,
                    &serde_json::from_value(json!({ "data": "2026-03-31", "motivo": "fim (fictício)" }))
                        .unwrap(),
                    "teste",
                )?;
                let mut nova = nova_pessoa(&format!("Mescla Nova {n}"), &cargo);
                nova.vinculo.inicio = Some("2026-06-01".into());
                let nova = pessoas::criar(tx, u, &nova, "teste")?;
                Ok((nova.id, antiga.id))
            });
            let versao = |id: &str| -> i64 {
                let id = id.to_string();
                como_direcao(a, move |tx, _| {
                    Ok(tx.query_row("SELECT versao FROM pessoa WHERE id = ?1", [&id], |r| r.get(0))?)
                })
            };
            let corpo = if caminho.ends_with("previa") {
                json!({ "sobrevivente_id": s, "duplicada_id": d })
            } else {
                json!({ "sobrevivente_id": s, "duplicada_id": d, "motivo": "duplicado (teste)",
                        "versao_sobrevivente": versao(&s), "versao_duplicada": versao(&d) })
            };
            (caminho.into(), Some(corpo))
        }
        ("get", "/api/v1/agora") => ("/api/v1/agora?em=2026-12-08T02:00".into(), None),
        ("get", "/api/v1/escala/{dia}") => ("/api/v1/escala/2026-12-08".into(), None),
        ("get", "/api/v1/feriados/sugestoes") => ("/api/v1/feriados/sugestoes?ano=2026".into(), None),
        ("patch", "/api/v1/instituicao/local") => (caminho.into(), Some(json!({ "uf": "ES" }))),
        ("get", "/api/v1/municipios") => ("/api/v1/municipios?uf=ES&q=vi".into(), None),
        ("get", "/api/v1/cep/{cep}") => ("/api/v1/cep/00000-000".into(), None),
        ("post", "/api/v1/feriados") => (
            caminho.into(),
            Some(
                json!({ "data": "2026-12-09", "nome": format!("Feriado de exemplo {n}"), "abrangencia": "municipal" }),
            ),
        ),
        ("patch" | "delete", "/api/v1/feriados/{id}") => {
            let id = como_direcao(a, |tx, d| {
                let f: escala::NovoFeriado = serde_json::from_value(
                    json!({ "data": "2026-12-10", "nome": format!("Feriado velho {n}"), "abrangencia": "estadual" }),
                )
                .unwrap();
                escala::criar_feriado(tx, d, &f)
            });
            let corpo =
                (metodo == "patch").then(|| json!({ "nome": format!("Feriado corrigido {n}"), "versao": 1 }));
            (format!("/api/v1/feriados/{id}"), corpo)
        }
        ("post", "/api/v1/vinculos/{id}/adicionais") => (
            format!("/api/v1/vinculos/{}/adicionais", vinculo_novo(a, n).1),
            Some(json!({ "tipo": "insalubridade", "parametros": "grau de exemplo", "inicio": "2026-01-01" })),
        ),
        ("patch" | "delete", "/api/v1/adicionais/{id}") => {
            let (_, vinculo) = vinculo_novo(a, n);
            let id = como_direcao(a, |tx, d| {
                let b: ficha::DadosAdicional =
                    serde_json::from_value(json!({ "tipo": "salario_familia", "inicio": "2026-01-01" }))
                        .unwrap();
                Ok(ficha::criar_adicional(tx, d, &vinculo, &b)?.id)
            });
            let corpo = (metodo == "patch")
                .then(|| json!({ "tipo": "salario_familia", "inicio": "2026-02-01", "versao": 1 }));
            (format!("/api/v1/adicionais/{id}"), corpo)
        }
        // ---------- F1, fatia 1b ----------
        ("patch", "/api/v1/vinculos/{id}/matricula") => {
            let (_, vinculo) = vinculo_novo(a, n);
            let versao = versao_de(a, "vinculo", &vinculo);
            (
                format!("/api/v1/vinculos/{vinculo}/matricula"),
                Some(
                    json!({ "matricula": 500_000 + n, "motivo": "número digitado errado", "versao": versao }),
                ),
            )
        }
        ("patch", "/api/v1/vinculos/{id}") => {
            let (_, vinculo) = vinculo_novo(a, n);
            let versao = versao_de(a, "vinculo", &vinculo);
            (
                format!("/api/v1/vinculos/{vinculo}"),
                Some(json!({ "campo": "codigo_contabilidade", "valor": format!("C{n}"), "versao": versao })),
            )
        }
        ("post", "/api/v1/vinculos/{id}/departamento") => {
            let (_, vinculo) = vinculo_novo(a, n);
            let dep = como_direcao(a, |tx, d| {
                cadastros::criar_departamento(
                    tx,
                    d,
                    &serde_json::from_value(json!({ "nome": format!("Departamento {n}") })).unwrap(),
                )
            });
            (
                format!("/api/v1/vinculos/{vinculo}/departamento"),
                Some(json!({ "valor": dep, "a_partir_de": "2026-03-01", "tipo": "mudanca" })),
            )
        }
        ("post", "/api/v1/departamentos") => {
            (caminho.into(), Some(json!({ "nome": format!("Departamento Criado {n}") })))
        }
        ("patch", "/api/v1/departamentos/{id}") => {
            let dep = como_direcao(a, |tx, d| {
                cadastros::criar_departamento(
                    tx,
                    d,
                    &serde_json::from_value(json!({ "nome": format!("Departamento Velho {n}") })).unwrap(),
                )
            });
            (
                format!("/api/v1/departamentos/{dep}"),
                Some(json!({ "nome": format!("Departamento Novo {n}") })),
            )
        }
        ("post", "/api/v1/sindicatos") => {
            (caminho.into(), Some(json!({ "nome": format!("Sindicato Criado {n}") })))
        }
        ("patch", "/api/v1/sindicatos/{id}") => {
            let s = como_direcao(a, |tx, d| {
                cadastros::criar_sindicato(
                    tx,
                    d,
                    &serde_json::from_value(json!({ "nome": format!("Sindicato Velho {n}") })).unwrap(),
                )
            });
            (format!("/api/v1/sindicatos/{s}"), Some(json!({ "nome": format!("Sindicato Novo {n}") })))
        }
        ("post", "/api/v1/pessoas/{id}/contatos-emergencia") => (
            format!("/api/v1/pessoas/{}/contatos-emergencia", a.pessoa_id),
            Some(json!({ "nome": "Contato Exemplo", "celular": "00 0000 0000" })),
        ),
        ("patch" | "delete", "/api/v1/contatos-emergencia/{id}") => {
            let pessoa = a.pessoa_id.clone();
            let id = como_direcao(a, |tx, d| {
                let c: ficha::DadosContato =
                    serde_json::from_value(json!({ "nome": "Contato Exemplo", "celular": "00 0000 0000" }))
                        .unwrap();
                Ok(ficha::criar_contato(tx, d, &pessoa, &c)?.id)
            });
            let corpo =
                (metodo == "patch").then(|| json!({ "nome": "Contato Alterado", "celular": "00 0000 0001" }));
            (format!("/api/v1/contatos-emergencia/{id}"), corpo)
        }
        ("post", "/api/v1/pessoas/{id}/dependentes") => (
            format!("/api/v1/pessoas/{}/dependentes", a.pessoa_id),
            Some(
                json!({ "nome": "Dependente Exemplo", "relacao": "filho", "data_nascimento": "2015-04-10" }),
            ),
        ),
        ("patch" | "delete", "/api/v1/dependentes/{id}") => {
            let pessoa = a.pessoa_id.clone();
            let id = como_direcao(a, |tx, d| {
                let dep: ficha::DadosDependente =
                    serde_json::from_value(json!({ "nome": "Dependente Exemplo", "relacao": "outro" }))
                        .unwrap();
                Ok(ficha::criar_dependente(tx, d, &pessoa, &dep)?.id)
            });
            let corpo =
                (metodo == "patch").then(|| json!({ "nome": "Dependente Alterado", "relacao": "conjuge" }));
            (format!("/api/v1/dependentes/{id}"), corpo)
        }
        ("put", "/api/v1/vinculos/{id}/experiencia") => (
            format!("/api/v1/vinculos/{}/experiencia", vinculo_novo(a, n).1),
            Some(json!({ "inicio": "2026-01-01", "duracao_dias": 45 })),
        ),
        ("delete", "/api/v1/vinculos/{id}/experiencia") => {
            (format!("/api/v1/vinculos/{}/experiencia", vinculo_com_experiencia(a, n)), None)
        }
        ("post", "/api/v1/vinculos/{id}/experiencia/prorrogacoes") => (
            format!("/api/v1/vinculos/{}/experiencia/prorrogacoes", vinculo_com_experiencia(a, n)),
            Some(json!({ "data_prorrogacao": "2026-02-10", "novo_termino": "2026-03-31" })),
        ),
        ("delete", "/api/v1/prorrogacoes/{id}") => {
            let vinculo = vinculo_com_experiencia(a, n);
            let id = como_direcao(a, |tx, d| {
                let p: ficha::NovaProrrogacao = serde_json::from_value(
                    json!({ "data_prorrogacao": "2026-02-10", "novo_termino": "2026-03-31" }),
                )
                .unwrap();
                Ok(ficha::prorrogar(tx, d, &vinculo, &p)?.id)
            });
            (format!("/api/v1/prorrogacoes/{id}"), None)
        }
        ("post", "/api/v1/vinculos/{id}/beneficios") => (
            format!("/api/v1/vinculos/{}/beneficios", vinculo_novo(a, n).1),
            Some(json!({ "tipo": "vt", "quantidade": 2, "inicio": "2026-01-01" })),
        ),
        ("patch" | "delete", "/api/v1/beneficios/{id}") => {
            let (_, vinculo) = vinculo_novo(a, n);
            let id = como_direcao(a, |tx, d| {
                let b: ficha::DadosBeneficio =
                    serde_json::from_value(json!({ "tipo": "va", "inicio": "2026-01-01" })).unwrap();
                Ok(ficha::criar_beneficio(tx, d, &vinculo, &b)?.id)
            });
            let corpo =
                (metodo == "patch").then(|| json!({ "tipo": "va", "inicio": "2026-02-01", "versao": 1 }));
            (format!("/api/v1/beneficios/{id}"), corpo)
        }
        ("post", "/api/v1/ocorrencia-tipos") => (
            caminho.into(),
            Some(
                json!({ "nome": format!("Tipo Criado {n}"), "efeito": "afastamento", "classe_sensibilidade": "geral" }),
            ),
        ),
        ("patch", "/api/v1/ocorrencia-tipos/{id}") => {
            let id = como_direcao(a, |tx, d| {
                let t: ocorrencias::NovoOcorrenciaTipo = serde_json::from_value(
                    json!({ "nome": format!("Tipo Velho {n}"), "efeito": "afastamento", "classe_sensibilidade": "geral" }),
                )
                .unwrap();
                ocorrencias::criar_tipo(tx, d, &t)
            });
            (format!("/api/v1/ocorrencia-tipos/{id}"), Some(json!({ "nome": format!("Tipo Novo {n}") })))
        }
        ("post", "/api/v1/vinculos/{id}/ocorrencias") => (
            format!("/api/v1/vinculos/{}/ocorrencias", vinculo_novo(a, n).1),
            Some(json!({ "tipo_id": TIPO_FERIAS, "inicio": "2026-03-02", "fim": "2026-03-31" })),
        ),
        ("patch" | "delete", "/api/v1/ocorrencias/{id}") => {
            let (_, vinculo) = vinculo_novo(a, n);
            let id = como_direcao(a, |tx, d| {
                let o: ocorrencias::DadosOcorrencia = serde_json::from_value(
                    json!({ "tipo_id": TIPO_FERIAS, "inicio": "2026-03-02", "fim": "2026-03-31" }),
                )
                .unwrap();
                Ok(ocorrencias::criar(tx, d, vis_total(), &vinculo, &o)?.id)
            });
            let corpo = (metodo == "patch")
                .then(|| json!({ "tipo_id": TIPO_FERIAS, "inicio": "2026-03-02", "fim": "2026-03-21", "versao": 1 }));
            (format!("/api/v1/ocorrencias/{id}"), corpo)
        }
        ("post", "/api/v1/documento-categorias") => (
            caminho.into(),
            Some(json!({ "nome": format!("Categoria Criada {n}"), "classe_sensibilidade": "pessoal" })),
        ),
        ("patch", "/api/v1/documento-categorias/{id}") => {
            let id = como_direcao(a, |tx, d| {
                let c: documentos::NovaCategoria = serde_json::from_value(
                    json!({ "nome": format!("Categoria Velha {n}"), "classe_sensibilidade": "geral" }),
                )
                .unwrap();
                documentos::criar_categoria(tx, d, &c)
            });
            (format!("/api/v1/documento-categorias/{id}"), Some(json!({ "ordem": 5 })))
        }
        ("get", "/api/v1/pessoas/{id}/documentos") => {
            (format!("/api/v1/pessoas/{}/documentos", a.pessoa_id), None)
        }
        ("post", "/api/v1/pessoas/{id}/documentos") => {
            let sha = arquivo_reservado(a, n);
            (
                format!("/api/v1/pessoas/{}/documentos", a.pessoa_id),
                Some(
                    json!({ "categoria_id": CATEGORIA_GERAL, "titulo": format!("Documento {n}"), "arquivo_sha256": sha }),
                ),
            )
        }
        ("get", "/api/v1/documentos/{id}") => {
            (format!("/api/v1/documentos/{}", documento_novo(a, n, false).0), None)
        }
        ("get", "/api/v1/documentos/{id}/arquivo") => {
            (format!("/api/v1/documentos/{}/arquivo", documento_novo(a, n, false).0), None)
        }
        ("patch", "/api/v1/documentos/{id}") => (
            format!("/api/v1/documentos/{}", documento_novo(a, n, false).0),
            Some(json!({ "titulo": format!("Documento Renomeado {n}"), "versao": 1 })),
        ),
        ("post", "/api/v1/documentos/{id}/versoes") => {
            let (doc, _) = documento_novo(a, n, false);
            let sha = arquivo_reservado(a, n + 1_000_000);
            (format!("/api/v1/documentos/{doc}/versoes"), Some(json!({ "arquivo_sha256": sha, "versao": 1 })))
        }
        ("post", "/api/v1/documentos/{id}/lixeira") => (
            format!("/api/v1/documentos/{}/lixeira", documento_novo(a, n, false).0),
            Some(json!({ "versao": 1 })),
        ),
        ("post", "/api/v1/documentos/{id}/restaurar") => {
            let (doc, _) = documento_novo(a, n, false);
            let d2 = doc.clone();
            como_direcao(a, |tx, d| documentos::mover_lixeira(tx, d, vis_total(), &d2, 1, true));
            (format!("/api/v1/documentos/{doc}/restaurar"), Some(json!({ "versao": 2 })))
        }
        ("post", "/api/v1/documentos/{id}/ligacoes") => {
            let (doc, _) = documento_novo(a, n, false);
            let pessoa = a.pessoa_id.clone();
            let vinculo: String = a
                .estado
                .banco
                .ler_sync(move |c| {
                    Ok(c.query_row("SELECT id FROM vinculo WHERE pessoa_id = ?1", [&pessoa], |r| r.get(0))?)
                })
                .unwrap();
            (
                format!("/api/v1/documentos/{doc}/ligacoes"),
                Some(json!({ "alvo_tipo": "vinculo", "alvo_id": vinculo })),
            )
        }
        ("delete", "/api/v1/documento-ligacoes/{id}") => {
            let (_, lig) = documento_novo(a, n, true);
            (format!("/api/v1/documento-ligacoes/{}", lig.unwrap()), None)
        }
        ("post", "/api/v1/documentos/a-classificar") => {
            let sha = arquivo_reservado(a, n);
            (caminho.into(), Some(json!({ "arquivo_sha256": sha, "nome_original": "atestado_matriz.pdf" })))
        }
        ("post", "/api/v1/documentos/a-classificar/aplicar") => {
            (caminho.into(), Some(json!({ "ids": [a_classificar_novo(a, n)], "pessoa_id": a.pessoa_id })))
        }
        ("get", "/api/v1/documentos/a-classificar/sugestoes-da-pasta") => {
            (format!("{caminho}?grupo=Qualquer"), None)
        }
        ("post", "/api/v1/documentos/a-classificar/aceitar-sugestoes") => {
            (caminho.into(), Some(json!({ "itens": [{ "id": a_classificar_novo(a, n), "versao": 1 }] })))
        }
        ("post", "/api/v1/documentos/lotes/{id}/desfazer") => {
            let id = a_classificar_novo(a, n);
            let pessoa = a.pessoa_id.clone();
            let lote = como_direcao(a, |tx, d| {
                let p = serde_json::from_value(json!({ "ids": [id], "pessoa_id": pessoa })).unwrap();
                let vis = pessoas::Visibilidade::de(Papel::Direcao);
                zeris_servidor::triagem::aplicar(tx, d, vis, &p)
            });
            (format!("/api/v1/documentos/lotes/{}/desfazer", lote[0].lote_id.clone().unwrap()), None)
        }
        ("put", "/api/v1/folha-rubricas") => (caminho.into(), Some(json!({ "versao": 0, "colunas": [] }))),
        ("get", "/api/v1/folha/{competencia}") => ("/api/v1/folha/2026-12".into(), None),
        ("put", "/api/v1/folha/{competencia}/linhas/{vinculo_id}") => {
            let (_, vinculo) = vinculo_novo(a, n);
            a.estado
                .banco
                .escrever_sync(|tx| {
                    tx.execute(
                        "INSERT INTO vinculo_escala (id, vinculo_id, inicio, tipo_escala)
                         SELECT 'escala-' || id, id, inicio, 'expediente_5x2' FROM vinculo WHERE id = ?1
                            AND NOT EXISTS (SELECT 1 FROM vinculo_escala WHERE vinculo_id = ?1)",
                        [&vinculo],
                    )?;
                    Ok(tx.execute("UPDATE vinculo SET tipo = 'clt' WHERE id = ?1", [&vinculo])?)
                })
                .unwrap();
            (format!("/api/v1/folha/2026-12/linhas/{vinculo}"), Some(json!({ "lancado": true })))
        }
        ("get", "/api/v1/folha/{competencia}/complemento") => {
            ("/api/v1/folha/2026-12/complemento".into(), None)
        }
        ("put", "/api/v1/folha/{competencia}/complemento/{vinculo_id}") => (
            format!("/api/v1/folha/2030-01/complemento/{}", a.pessoa_id),
            Some(json!({ "lancado": true, "versao": 1 })),
        ),
        ("get", "/api/v1/folha/{competencia}/atestados") => ("/api/v1/folha/2030-01/atestados".into(), None),
        ("get", "/api/v1/folha/{competencia}/atestados.zip") => {
            ("/api/v1/folha/2030-01/atestados.zip".into(), None)
        }
        ("get", "/api/v1/paralelo/{competencia}") => ("/api/v1/paralelo/2030-01".into(), None),
        ("post", "/api/v1/paralelo/{competencia}/arquivo") => {
            ("/api/v1/paralelo/2030-01/arquivo".into(), None)
        }
        ("put", "/api/v1/paralelo/{competencia}/colunas") => (
            "/api/v1/paralelo/2030-01/colunas".into(),
            Some(json!({ "beneficio": "va", "campo": "base", "coluna": 0 })),
        ),
        ("put", "/api/v1/paralelo/{competencia}/casamentos") => (
            "/api/v1/paralelo/2030-01/casamentos".into(),
            Some(json!({ "nome": "Nome Fictício", "ignorar": true })),
        ),
        ("put", "/api/v1/paralelo/{competencia}/classificacoes") => {
            ("/api/v1/paralelo/2030-01/classificacoes".into(), Some(json!({ "itens": [] })))
        }
        ("get", "/api/v1/paralelo/{competencia}/diferencas.csv") => {
            ("/api/v1/paralelo/2030-01/diferencas.csv".into(), None)
        }
        ("get", "/api/v1/documentos/{id}/sugestoes") => {
            (format!("/api/v1/documentos/{}/sugestoes", a_classificar_novo(a, n)), None)
        }
        ("post", "/api/v1/documentos/{id}/classificar") => (
            format!("/api/v1/documentos/{}/classificar", a_classificar_novo(a, n)),
            Some(json!({ "pessoa_id": a.pessoa_id, "categoria_id": CATEGORIA_GERAL, "versao": 1 })),
        ),
        ("post", "/api/v1/documentos/{id}/fora-de-escopo") => (
            format!("/api/v1/documentos/{}/fora-de-escopo", a_classificar_novo(a, n)),
            Some(json!({ "versao": 1 })),
        ),
        ("post", "/api/v1/documentos/{id}/descartar") => (
            format!("/api/v1/documentos/{}/descartar", documento_novo(a, n, false).0),
            Some(json!({ "motivo": "enviado por engano", "versao": 1 })),
        ),
        (
            "post",
            "/api/v1/documentos/{id}/descartar-duplicata" | "/api/v1/documentos/{id}/manter-duplicata",
        ) => {
            documento_novo(a, n, false);
            let acao = caminho.rsplit('/').next().unwrap();
            (format!("/api/v1/documentos/{}/{acao}", a_classificar_novo(a, n)), Some(json!({ "versao": 1 })))
        }
        ("get", "/api/v1/documentos/{id}/paginas/{n}/arquivo") => {
            let (p1, p2) = (png_reservado(a, 2 * n), png_reservado(a, 2 * n + 1));
            let pessoa = a.pessoa_id.clone();
            let doc = como_direcao(a, |tx, d| {
                let novo: documentos::NovoDocumento = serde_json::from_value(json!({
                    "categoria_id": CATEGORIA_GERAL, "titulo": format!("Fotos {n}"), "arquivo_sha256": p1,
                    "mais_paginas": [{ "sha256": p2 }],
                }))
                .unwrap();
                Ok(documentos::criar(tx, d, vis_total(), &pessoa, &novo, None)?.id)
            });
            (format!("/api/v1/documentos/{doc}/paginas/2/arquivo"), None)
        }
        ("post", "/api/v1/atestados") => {
            let (pessoa, _) = vinculo_novo(a, n);
            let sha = arquivo_reservado(a, n);
            (
                caminho.into(),
                Some(json!({ "pessoa_id": pessoa, "inicio": "2026-02-02", "fim": "2026-02-03",
                             "arquivos": [{ "sha256": sha }] })),
            )
        }
        ("post", "/api/v1/documento-palavras") => {
            (caminho.into(), Some(json!({ "palavra": format!("nova{n}"), "categoria_id": CATEGORIA_GERAL })))
        }
        ("patch", "/api/v1/documento-palavras/{id}") => (
            format!("/api/v1/documento-palavras/{}", palavra_nova(a, n)),
            Some(json!({ "palavra": format!("trocada{n}"), "categoria_id": CATEGORIA_GERAL })),
        ),
        ("delete", "/api/v1/documento-palavras/{id}") => {
            (format!("/api/v1/documento-palavras/{}", palavra_nova(a, n)), None)
        }
        ("put", "/api/v1/usuarios/{id}/pessoa") => {
            (format!("/api/v1/usuarios/{alvo}/pessoa"), Some(json!({ "pessoa_id": a.pessoa_id })))
        }
        // ---------- F2, fatia 1 ----------
        ("get", "/api/v1/ocorrencias") => ("/api/v1/ocorrencias?competencia=2026-03".into(), None),
        ("post", "/api/v1/ocorrencias") => (
            caminho.into(),
            Some(json!({ "pessoa_id": vinculo_novo(a, n).0, "tipo_id": TIPO_FALTA, "inicio": "2026-03-03" })),
        ),
        ("post", "/api/v1/ocorrencias/previa") => (
            caminho.into(),
            Some(
                json!({ "dados": { "pessoa_id": vinculo_novo(a, n).0, "tipo_id": TIPO_FALTA, "inicio": "2026-03-03" } }),
            ),
        ),
        ("get" | "put", "/api/v1/ocorrencias/{id}") | ("post", "/api/v1/ocorrencias/{id}/excluir") => {
            let id = falta_nova(a, n, &autor_da_sessao(a, sessao_id));
            let corpo = (metodo == "put").then(|| {
                json!({ "pessoa_id": a.pessoa_id, "tipo_id": TIPO_FALTA, "inicio": "2026-03-04", "versao": 1 })
            });
            (caminho.replace("{id}", &id), corpo)
        }
        ("post", "/api/v1/ocorrencias/{id}/desfazer") => {
            // Desfazer é da última ação de quem chama: a linha nasce em nome da própria sessão.
            let id = falta_nova(a, n, &autor_da_sessao(a, sessao_id));
            (caminho.replace("{id}", &id), None)
        }
        ("get", "/api/v1/ocorrencias/sugestoes") => {
            ("/api/v1/ocorrencias/sugestoes?texto=pessoa&data=2026-03-03".into(), None)
        }
        ("post", "/api/v1/ocorrencias/colar/previa") => (
            caminho.into(),
            Some(
                json!({ "ano": 2026, "linhas": [{ "pessoa": "Pessoa Exemplo", "tipo": "F", "inicio": "03/03" }] }),
            ),
        ),
        ("post", "/api/v1/ocorrencias/colar") => (
            caminho.into(),
            Some(
                json!({ "linhas": [{ "pessoa_id": vinculo_novo(a, n).0, "tipo_id": TIPO_FALTA, "inicio": "2026-03-05" }] }),
            ),
        ),
        ("post", "/api/v1/ocorrencias/{id}/anexos") => {
            let id = atestado_novo(a, n);
            let sha = arquivo_reservado(a, n);
            (caminho.replace("{id}", &id), Some(json!({ "arquivos": [{ "sha256": sha }] })))
        }
        ("get", "/api/v1/ocorrencias/atestados/anexos") => {
            let id = atestado_novo(a, n);
            let sha = arquivo_reservado(a, n);
            como_direcao(a, |tx, d| {
                let anexo = serde_json::from_value(json!({ "arquivos": [{ "sha256": sha }] })).unwrap();
                grade::anexar(tx, d, vis_total(), &id, &anexo, None)
            });
            ("/api/v1/ocorrencias/atestados/anexos?competencia=2026-04".into(), None)
        }
        ("get", "/api/v1/ocorrencias/exportar") => {
            ("/api/v1/ocorrencias/exportar?competencia=2026-04".into(), None)
        }
        ("post", "/api/v1/fornecedores") => {
            (caminho.into(), Some(json!({ "nome": format!("Fornecedor Exemplo {n}") })))
        }
        ("patch", "/api/v1/fornecedores/{id}") => {
            let (id, versao) = como_direcao(a, |tx, d| {
                let novo =
                    serde_json::from_value(json!({ "nome": format!("Fornecedor Velho {n}") })).unwrap();
                let id = fornecedores::criar(tx, d, &novo)?;
                let versao: i64 =
                    tx.query_row("SELECT versao FROM fornecedor WHERE id = ?1", [&id], |r| r.get(0))?;
                Ok((id, versao))
            });
            (
                caminho.replace("{id}", &id),
                Some(json!({ "contato": "contato@exemplo.invalid", "versao": versao })),
            )
        }
        ("get", "/api/v1/parametros/{chave}/impacto") => {
            ("/api/v1/parametros/va_dia/impacto?a_partir_de=2026-03-01".into(), None)
        }
        ("post", "/api/v1/vinculos/{id}/elegibilidade") => (
            format!("/api/v1/vinculos/{}/elegibilidade", vinculo_novo(a, n).1),
            Some(
                json!({ "valor": { "va": true, "vt": true, "adiantamento": false }, "a_partir_de": "2026-03-01",
                         "tipo": "mudanca" }),
            ),
        ),
        ("post", "/api/v1/lancamentos") => (
            caminho.into(),
            Some(json!({ "vinculo_id": vinculo_novo(a, n).1, "natureza": "credito_va", "meio": "flash",
                         "competencia": "2026-03", "data": "2026-03-01", "valor_centavos": 10_000 })),
        ),
        ("post", "/api/v1/lancamentos/{id}/estorno") => {
            let (_, vinculo) = vinculo_novo(a, n);
            let id = como_direcao(a, |tx, d| {
                let l: livro::NovoLancamento = serde_json::from_value(json!({
                    "vinculo_id": vinculo, "natureza": "credito_va", "meio": "flash",
                    "competencia": "2026-03", "data": "2026-03-01", "valor_centavos": 10_000 }))
                .unwrap();
                livro::lancar(tx, d, &l)
            });
            (format!("/api/v1/lancamentos/{id}/estorno"), Some(json!({ "motivo": "Teste da matriz" })))
        }
        ("get", "/api/v1/extras") => (caminho.into(), None),
        ("post", "/api/v1/extras/quitacoes") => {
            let (_, vinculo) = vinculo_novo(a, n);
            let id = como_direcao(a, |tx, d| {
                let o: ocorrencias::DadosOcorrencia = serde_json::from_value(json!({
                    "tipo_id": TIPO_EXTRA_MATRIZ, "inicio": "2026-12-08",
                    "extra": { "modalidade": "interno_por_fora" } }))
                .unwrap();
                Ok(ocorrencias::criar(tx, d, vis_total(), &vinculo, &o)?.id)
            });
            (caminho.into(), Some(json!({ "itens": [{ "ocorrencia_id": id }], "data": "2026-12-20" })))
        }
        ("get", "/api/v1/pessoas/{id}/extrato")
        | ("get", "/api/v1/pessoas/{id}/extrato/exportar")
        | ("get", "/api/v1/pessoas/{id}/previsto") => (caminho.replace("{id}", &a.pessoa_id), None),
        ("post", "/api/v1/apuracoes/{competencia}/calcular")
        | ("get", "/api/v1/apuracoes/{competencia}")
        | ("get", "/api/v1/apuracoes/{competencia}/exportar") => {
            (caminho.replace("{competencia}", "2026-12"), None)
        }
        ("get", "/api/v1/fechamentos/{competencia}")
        | ("get", "/api/v1/fechamentos/{competencia}/deriva") => {
            (caminho.replace("{competencia}", "2026-12"), None)
        }
        ("get", "/api/v1/compensacoes") => (caminho.into(), None),
        ("post", "/api/v1/fechamentos/{competencia}/aprovar") => {
            let (c, ..) = competencia_sintetica(a, n, Etapa::Calculada);
            (caminho.replace("{competencia}", &c), None)
        }
        ("post", "/api/v1/fechamentos/{competencia}/ciente") => {
            let (c, _, chave, _) = competencia_sintetica(a, n, Etapa::Calculada);
            (caminho.replace("{competencia}", &c), Some(json!({ "chave": chave, "ciente": true })))
        }
        ("post", "/api/v1/fechamentos/{competencia}/enviado") => {
            let (c, ..) = competencia_sintetica(a, n, Etapa::Aprovada);
            let data = zeris_dominio::formatar_data(zeris_servidor::relogio::hoje());
            (caminho.replace("{competencia}", &c), Some(json!({ "data": data })))
        }
        ("post", "/api/v1/fechamentos/{competencia}/retificar") => {
            let (c, _, _, assinatura) = competencia_sintetica(a, n, Etapa::ComDeriva);
            (
                caminho.replace("{competencia}", &c),
                Some(json!({ "motivo": "Teste da matriz", "assinatura": assinatura })),
            )
        }
        ("post", "/api/v1/fechamentos/{competencia}/levar") => {
            let (c, _, _, assinatura) = competencia_sintetica(a, n, Etapa::ComDeriva);
            (caminho.replace("{competencia}", &c), Some(json!({ "assinatura": assinatura })))
        }
        ("get", "/api/v1/fechamentos/{competencia}/versoes/{versao}") => {
            let (c, ..) = competencia_sintetica(a, n, Etapa::Aprovada);
            (format!("/api/v1/fechamentos/{c}/versoes/1"), None)
        }
        ("post", "/api/v1/compensacoes/{id}/lancar") | ("post", "/api/v1/compensacoes/{id}/dispensar") => {
            let (c, vinculo, ..) = competencia_sintetica(a, n, Etapa::Aprovada);
            let id = como_direcao(a, |tx, d| {
                let id = zeris_servidor::relogio::novo_id();
                tx.execute(
                    "INSERT INTO pendencia_compensacao (id, competencia, versao, vinculo_id, rubrica, anterior_centavos,
                            previsto_centavos, valor_centavos, criado_em, criado_por)
                     VALUES (?1, ?2, 2, ?3, 'adiantamento', 0, 100, 100, ?4, ?5)",
                    rusqlite::params![id, c, vinculo, zeris_servidor::relogio::agora(), d],
                )?;
                Ok(id)
            });
            let corpo = if caminho.ends_with("lancar") {
                json!({ "competencia": format!("{}-02", 2500 + n / 12), "data": "2026-12-20", "meio": "pix" })
            } else {
                json!({ "motivo": "Teste da matriz" })
            };
            (caminho.replace("{id}", &id), Some(corpo))
        }
        ("get", "/api/v1/concessoes") => (caminho.into(), None),
        ("post", "/api/v1/concessoes") => {
            let ocorrencia = falta_sintetica(a, n);
            (
                caminho.into(),
                Some(json!({ "tipo": "abono", "ocorrencia_id": ocorrencia, "motivo": "Matriz" })),
            )
        }
        ("post", "/api/v1/concessoes/{id}/revogar") => {
            let ocorrencia = falta_sintetica(a, n);
            let id = como_direcao(a, |tx, d| {
                let p = serde_json::from_value(
                    json!({ "tipo": "abono", "ocorrencia_id": ocorrencia, "motivo": "Matriz" }),
                )
                .unwrap();
                Ok(zeris_servidor::concessoes::conceder(tx, d, &p)?.id)
            });
            (format!("/api/v1/concessoes/{id}/revogar"), Some(json!({ "motivo": "Teste da matriz" })))
        }
        ("post", "/api/v1/apuracoes/itens/{id}/ajuste") => {
            let (_, vinculo) = vinculo_novo(a, n);
            let id = como_direcao(a, |tx, d| {
                let id = zeris_servidor::relogio::novo_id();
                tx.execute(
                    "INSERT INTO apuracao_item (id, vinculo_id, competencia, rubrica, regra, valor_calculado, memoria,
                                                calculado_em, calculado_por)
                     VALUES (?1, ?2, '2026-11', 'va', 'va_v2', 100, '{}', ?3, ?4)",
                    rusqlite::params![id, vinculo, zeris_servidor::relogio::agora(), d],
                )?;
                Ok(id)
            });
            (
                format!("/api/v1/apuracoes/itens/{id}/ajuste"),
                Some(json!({ "valor_centavos": 50, "motivo": "Teste da matriz", "versao": 1 })),
            )
        }
        ("put", "/api/v1/parametros/{chave}") => {
            // Cada chamada abre um valor novo depois do último.
            let dia: String = como_direcao(a, |tx, _| {
                Ok(tx.query_row(
                    "SELECT date(max(inicio), '+1 day') FROM parametro WHERE chave = 'extra_terceirizado'",
                    [],
                    |r| r.get(0),
                )?)
            });
            (
                "/api/v1/parametros/extra_terceirizado".into(),
                Some(json!({ "valor": 23_000, "a_partir_de": dia, "motivo": "Teste da matriz" })),
            )
        }
        ("get", "/api/v1/escala/calendario") => {
            ("/api/v1/escala/calendario?competencia=2026-03".into(), None)
        }
        ("post", "/api/v1/escala/trocas/previa") | ("post", "/api/v1/escala/trocas") => {
            (caminho.into(), Some(troca_nova(a, n)))
        }
        ("get", "/api/v1/importacoes/{id}")
        | ("post", "/api/v1/importacoes/{id}/cancelar")
        | ("get", "/api/v1/importacoes/{id}/relatorio.csv") => {
            (caminho.replace("{id}", &importacao_nova(a, n)), None)
        }
        ("put", "/api/v1/importacoes/{id}/decisoes") => (
            caminho.replace("{id}", &importacao_nova(a, n)),
            Some(json!({ "versao": 1, "linhas": [{ "n": 1, "acao": "ignorar" }] })),
        ),
        ("post", "/api/v1/importacoes/{id}/aplicar") => {
            (caminho.replace("{id}", &importacao_nova(a, n)), Some(json!({ "versao": 1 })))
        }
        (_, c) if !c.contains('{') => (c.into(), None),
        _ => panic!("a matriz não sabe montar {metodo} {caminho}; acrescente em `preparar`"),
    }
}

#[tokio::test]
async fn cada_papel_recebe_o_status_esperado_em_cada_rota() {
    let a = ambiente();
    let mut divergencias = Vec::new();
    let mut n = 0;
    for &(metodo, caminho, acesso, ok) in MATRIZ {
        for p in PERSONAS {
            n += 1;
            let sessao = p.login().map(|l| sessao_nova(&a, l));
            let sid = sessao.as_ref().map_or_else(|| "sem-sessao".to_string(), |s| s.1.clone());
            let (uri, corpo) = preparar(&a, metodo, caminho, &sid, n);
            let mut req = Request::builder()
                .method(metodo.to_uppercase().as_str())
                .uri(&uri)
                .header(header::ORIGIN, ORIGEM)
                .header("idempotency-key", format!("matriz-chave-{n}"));
            if let Some((cookie, _)) = &sessao {
                req = req.header(header::COOKIE, cookie);
            }
            // As rotas com corpo que não é JSON.
            let imagem = (metodo, caminho) == ("put", "/api/v1/eu/foto");
            let arquivo = (metodo, caminho) == ("post", "/api/v1/arquivos");
            let planilha = (metodo, caminho) == ("post", "/api/v1/importacoes/ocorrencias");
            let req = match corpo {
                None if imagem => req.body(Body::from(png_sintetico())),
                None if arquivo => req.body(Body::from(pdf_sintetico(n))),
                None if planilha => req.body(Body::from(planilha_matriz(n))),
                Some(v) => {
                    req.header(header::CONTENT_TYPE, "application/json").body(Body::from(v.to_string()))
                }
                None => req.body(Body::empty()),
            }
            .unwrap();
            let resp = rotas(a.estado.clone()).oneshot(req).await.unwrap();
            let status = resp.status();
            let esperado = esperado(acesso, ok, p);
            if status != StatusCode::from_u16(esperado).unwrap() {
                let bytes = resp.into_body().collect().await.unwrap().to_bytes();
                divergencias.push(format!(
                    "{metodo} {caminho} como {p:?}: esperado {esperado}, veio {} {}",
                    status.as_u16(),
                    String::from_utf8_lossy(&bytes)
                ));
            }
        }
    }
    assert!(divergencias.is_empty(), "matriz papel × rota divergente:\n{}", divergencias.join("\n"));
}

/// Uma falta nova, num vínculo novo.
fn falta_sintetica(a: &Ambiente, n: usize) -> String {
    let (_, vinculo) = vinculo_novo(a, n);
    como_direcao(a, |tx, d| {
        let id = zeris_servidor::relogio::novo_id();
        tx.execute(
            "INSERT INTO ocorrencia (id, vinculo_id, tipo_id, inicio, fim, registrado_em, registrado_por)
             VALUES (?1, ?2, '01a25104-d198-7018-8018-000000000018', '2026-11-03', '2026-11-03', ?3, ?4)",
            rusqlite::params![id, vinculo, zeris_servidor::relogio::agora(), d],
        )?;
        Ok(id)
    })
}
