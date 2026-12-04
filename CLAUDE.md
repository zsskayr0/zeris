# ZERIS — instruções para agentes

Sistema de RH, documentos e fechamento mensal de uma ILPI com cerca de 30 funcionários.

**A documentação de projeto fica fora deste repositório**, na pasta acima (`../`), e não é publicada. Antes de mudar algo, leia a decisão que se aplica:
- decisões: `../docs/discovery/DECISOES.md`;
- ADRs: `../docs/adr/`;
- entregáveis: `../ZERIS-*.md`.

Não copie essa documentação para dentro do repositório: ele é público.

## Regras inegociáveis
- **Sem dados reais** no repositório, em testes, fixtures, logs ou ambiente de desenvolvimento (ADR 0016). Use o gerador sintético ou `fixtures/sinteticos/`. O hook `.githooks/pre-commit` barra CPF, telefone e planilhas; nunca use `--no-verify`.
- **Não invente regra trabalhista** nem valor legal. Se faltar uma regra, deixe-a parametrizada e marcada como pendente em `../docs/discovery/DECISOES.md`.
- Ao documentar, distinga FATO, HIPÓTESE, RECOMENDAÇÃO e DECISÃO APROVADA.
- Textos de interface e documentação em português do Brasil. Identificadores de domínio também em português (`pessoa`, `vinculo`, `competencia`).

## Arquitetura (resumo)
- Monólito modular em Rust/Axum que serve uma SPA React no mesmo domínio (ADR 0001, 0009).
- Workspace Cargo:
  - `crates/zeris-dominio`: tipos e regras puras, sem I/O;
  - `crates/zeris-servidor`: banco, blobs, HTTP e o binário `zeris`.
- SQLite (ADR 0002):
  - WAL, `STRICT`, `foreign_keys=ON`, `synchronous=FULL`;
  - uma conexão de escrita com `BEGIN IMMEDIATE`, mais um pool de leitura `query_only`.
- Migrações em `crates/zeris-servidor/migracoes/NNNN_nome.sql`:
  - **só para frente**: uma migração aplicada nunca é editada; mude com uma nova;
  - snapshot automático antes de aplicar.
- Documentos (ADR 0003):
  - endereçados por SHA-256 em `blobs/sha256/ab/cd/<hash>`;
  - imutáveis;
  - protocolo de escrita: tmp → hash → bytes mágicos → fsync → rename → commit no banco.

## Convenções de dados
| Tema | Convenção |
|---|---|
| IDs | UUIDv7 em `TEXT` |
| Dinheiro | `INTEGER` em centavos (`Centavos`); nunca `f64` |
| Percentual | Inteiro em base 1/10000 |
| Datas | `YYYY-MM-DD`; competência `YYYY-MM`; timestamps em UTC RFC 3339 |
| Vigência | Intervalo `[inicio, fim)`, `fim` nulo = vigente, sem sobreposição. "Mudança" fecha a linha e abre outra; "correção" edita no lugar |
| Auditoria | Append-only, na **mesma transação** da escrita |
| Acesso | Papéis `direcao`, `administrativo`, `consulta`; o acesso sensível é registrado em `acesso_sensivel` (ADR 0013) |

## Comandos
```
cargo test --workspace
cargo run -p zeris-servidor -- migrate     # cria/atualiza o banco em ./dados-dev
cargo run -p zeris-servidor -- criar-admin --login direcao --nome "Direção"
cargo run -p zeris-servidor -- serve        # http://127.0.0.1:8480
```
