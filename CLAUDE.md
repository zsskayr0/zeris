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
  - `crates/zeris-servidor`: banco, blobs, HTTP e o binário `zeris`;
  - `web/`: SPA React + TypeScript (Vite, TanStack Router/Query, Tailwind 4, React Hook Form + Zod).
- API JSON em `/api/v1`, mesma origem da interface, sessão por cookie `HttpOnly`.
  - **Contrato gerado do código** (`utoipa`, `crates/zeris-servidor/src/api.rs`) → `web/src/api/openapi.json` → `schema.d.ts` (`openapi-typescript`). Nunca escreva tipos de API à mão. Mudou rota ou tipo? Rode `npm run gerar:api` em `web/`; um teste Rust falha se o contrato versionado estiver desatualizado.
  - Rotas de dados usam o extrator `Autenticado` (recusa troca de senha pendente); só `eu`, `eu/senha` e `DELETE sessao` usam `Sessao`.
  - A interface não deduz permissão: mostra o que o servidor devolve e trata 403.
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
| Datas | `YYYY-MM-DD`; competência `YYYY-MM`; timestamps em UTC RFC 3339 com largura fixa (`relogio::formatar`: `2026-12-04T14:50:00.000Z`), para a ordem de texto no SQLite ser a ordem do tempo |
| Vigência | Intervalo `[inicio, fim)`, `fim` nulo = vigente, sem sobreposição. "Mudança" fecha a linha e abre outra; "correção" edita no lugar |
| Auditoria | Append-only, na **mesma transação** da escrita |
| Acesso | Papéis `direcao`, `administrativo`, `consulta`; o acesso sensível é registrado em `acesso_sensivel` (ADR 0013) |

## Interface (`web/`)
- Cores e tamanhos só pelos tokens de `web/src/styles.css`; a paleta padrão do Tailwind está zerada. O contraste AA dos pares, nos dois temas, é conferido em `tokens.test.ts`.
- Tema escuro por padrão; o claro sobrescreve as cores em `html[data-tema="claro"]`. A escolha (Minha conta › Aparência) fica no cookie `zeris-tema`, lido antes da pintura por `web/public/tema-inicial.js` (sem localStorage).
- Fontes OFL servidas pelo próprio ZERIS (`@fontsource`, só subconjunto latino): Inter no corpo, Space Grotesk na marca e nos títulos de tela, JetBrains Mono em links e valores técnicos. Mudou uma fonte? Rode `npm run licencas` (gera `src/assets/licencas.json`; `licencas.test.ts` confere).
- `convencoes.test.ts` barra classe arbitrária (`w-[…]`), cor literal, `window.confirm`, `<select>` nativo, `dangerouslySetInnerHTML` e `localStorage`.
- Componentes primitivos em `web/src/componentes/ui/` (`Botao`, `Campo`, `Aviso`, `Cartao`); status sempre com ícone + texto.
- Diálogos com `Dialogo` (`<dialog>` nativo); escolha entre poucas opções com `Opcoes` (rádios com descrição).
- O menu e as telas de Ajustes seguem `eu.capacidades`, nunca `eu.papel`.
- Testes de fluxo usam `teste/servidor.ts` (fetch falso) e `createMemoryHistory`.
- Fluxos críticos em `web/e2e/` (Playwright) contra o servidor real com banco temporário (`e2e/servidor.mjs`); só dados sintéticos.

## Comandos
```
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all
cargo run -p zeris-servidor -- migrate     # cria/atualiza o banco em ./dados-dev
cargo run -p zeris-servidor -- criar-admin --login direcao --nome "Direção"
cargo run -p zeris-servidor -- serve        # http://127.0.0.1:8480 (serve web/dist se existir)

cd web
npm ci
npm test                 # Vitest
npm run build            # tsc + Vite → web/dist
npm run gerar:api        # contrato OpenAPI → tipos TypeScript
npm run e2e              # Playwright (precisa de web/dist; ZERIS_PW_CANAL=msedge usa o Edge instalado)
```

Desenvolvimento com recarga da interface (dois terminais):
```
cargo run -p zeris-servidor -- serve --origens http://localhost:5173
cd web && npm run dev    # http://localhost:5173, com /api e /health encaminhados ao 8480
```
