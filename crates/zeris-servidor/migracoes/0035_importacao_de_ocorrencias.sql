-- D51: a importação de ocorrências lê um modelo do próprio ZERIS (XLSX ou CSV). Saem as colunas
-- do formato de planilha anterior; a origem `legado_planilha` vira `importacao`.
-- SQLite não altera CHECK: as tabelas são recriadas com as chaves estrangeiras desligadas e o
-- migrador confere `foreign_key_check` antes do commit.

-- ---------- ocorrência: origem `importacao` ----------
CREATE TABLE ocorrencia_nova (
    id                  TEXT PRIMARY KEY,
    vinculo_id          TEXT REFERENCES vinculo (id),
    fornecedor_id       TEXT REFERENCES fornecedor (id),
    tipo_id             TEXT NOT NULL REFERENCES ocorrencia_tipo (id),
    inicio              TEXT NOT NULL CHECK (date(inicio) = inicio),
    fim                 TEXT CHECK (fim IS NULL OR (date(fim) = fim AND fim >= inicio)),
    -- Duração da falta parcial, em minutos.
    minutos             INTEGER CHECK (minutos IS NULL OR minutos BETWEEN 1 AND 1440),
    -- O extra cobre qual ausência (opcional). Conferido no código.
    cobre_ocorrencia_id TEXT,
    observacao          TEXT,
    origem              TEXT NOT NULL DEFAULT 'manual' CHECK (origem IN ('manual', 'importacao', 'marqponto')),
    ref_externa         TEXT,
    -- 1 = os dias foram marcados à mão (sem escala, ou a escala não reflete a realidade).
    dias_manuais        INTEGER NOT NULL DEFAULT 0 CHECK (dias_manuais IN (0, 1)),
    dias_derivados_em   TEXT,
    registrado_em       TEXT NOT NULL,
    registrado_por      TEXT REFERENCES usuario (id),
    versao              INTEGER NOT NULL DEFAULT 1 CHECK (versao >= 1),
    excluida_em         TEXT,
    CHECK (vinculo_id IS NOT NULL OR fornecedor_id IS NOT NULL)
) STRICT;
INSERT INTO ocorrencia_nova (id, vinculo_id, fornecedor_id, tipo_id, inicio, fim, minutos, cobre_ocorrencia_id,
                             observacao, origem, ref_externa, dias_manuais, dias_derivados_em, registrado_em,
                             registrado_por, versao, excluida_em)
    SELECT id, vinculo_id, fornecedor_id, tipo_id, inicio, fim, minutos, cobre_ocorrencia_id, observacao,
           CASE origem WHEN 'legado_planilha' THEN 'importacao' ELSE origem END, ref_externa, dias_manuais,
           dias_derivados_em, registrado_em, registrado_por, versao, excluida_em
    FROM ocorrencia;
DROP TABLE ocorrencia;
ALTER TABLE ocorrencia_nova RENAME TO ocorrencia;
CREATE INDEX ocorrencia_por_vinculo ON ocorrencia (vinculo_id, inicio);
CREATE INDEX ocorrencia_por_inicio ON ocorrencia (inicio);
CREATE INDEX ocorrencia_por_cobre ON ocorrencia (cobre_ocorrencia_id) WHERE cobre_ocorrencia_id IS NOT NULL;
CREATE UNIQUE INDEX ocorrencia_por_ref_externa ON ocorrencia (origem, ref_externa)
    WHERE ref_externa IS NOT NULL AND excluida_em IS NULL;

-- ---------- extra: o importado não tem valor nem, se pago, o dia ----------
-- O lançamento pela tela continua exigindo os dois (validação da aplicação).
CREATE TABLE ocorrencia_extra_nova (
    ocorrencia_id  TEXT PRIMARY KEY REFERENCES ocorrencia (id),
    modalidade     TEXT NOT NULL CHECK (modalidade IN (
                       'interno_holerite', 'interno_por_fora', 'externo_conhecido', 'externo_emergencia',
                       'terceirizado')),
    valor_centavos INTEGER CHECK (valor_centavos IS NULL OR valor_centavos >= 0),
    percentual     INTEGER CHECK (percentual IS NULL OR percentual >= 0),
    parametro_id   TEXT REFERENCES parametro (id),
    padrao         INTEGER,
    valor_motivo   TEXT,
    pagamento      TEXT CHECK (pagamento IS NULL OR pagamento IN ('a_pagar', 'pago')),
    pago_em        TEXT CHECK (pago_em IS NULL OR date(pago_em) = pago_em),
    turno          TEXT CHECK (turno IS NULL OR turno IN ('D', 'N')),
    CHECK (modalidade <> 'interno_holerite' OR valor_centavos IS NULL),
    CHECK (modalidade = 'interno_holerite' OR percentual IS NULL),
    CHECK (modalidade = 'interno_holerite' OR pagamento IS NOT NULL),
    CHECK (pago_em IS NULL OR pagamento = 'pago')
) STRICT;
INSERT INTO ocorrencia_extra_nova (ocorrencia_id, modalidade, valor_centavos, percentual, parametro_id, padrao,
                                   valor_motivo, pagamento, pago_em, turno)
    SELECT ocorrencia_id, modalidade, valor_centavos, percentual, parametro_id, padrao, valor_motivo, pagamento,
           pago_em, turno
    FROM ocorrencia_extra;
DROP TABLE ocorrencia_extra;
ALTER TABLE ocorrencia_extra_nova RENAME TO ocorrencia_extra;

-- ---------- lote de importação: fonte `ocorrencias` ----------
CREATE TABLE importacao_lote_novo (
    id             TEXT PRIMARY KEY,
    fonte          TEXT NOT NULL CHECK (fonte IN ('ocorrencias', 'drive')),
    arquivo_sha256 TEXT REFERENCES blob (sha256),
    nome_arquivo   TEXT,
    estado         TEXT NOT NULL CHECK (estado IN ('analisado', 'aplicado', 'cancelado')),
    versao         INTEGER NOT NULL DEFAULT 1,
    relatorio      TEXT,
    -- Avisos da leitura do arquivo (JSON: lista de textos).
    avisos         TEXT,
    -- "Extras até a competência X já foram pagos": marcado ou não, e X (NULL = o padrão calculado).
    extras_pagos        INTEGER NOT NULL DEFAULT 1 CHECK (extras_pagos IN (0, 1)),
    extras_pagos_ate    TEXT,
    criado_em      TEXT NOT NULL,
    criado_por     TEXT NOT NULL REFERENCES usuario (id),
    aplicado_em    TEXT,
    aplicado_por   TEXT REFERENCES usuario (id),
    CHECK (fonte <> 'ocorrencias' OR arquivo_sha256 IS NOT NULL)
) STRICT;
-- Um lote do formato anterior ainda em análise não tem como ser retomado: fica cancelado.
INSERT INTO importacao_lote_novo (id, fonte, arquivo_sha256, nome_arquivo, estado, versao, relatorio,
                                  criado_em, criado_por, aplicado_em, aplicado_por)
    SELECT id, CASE fonte WHEN 'drive' THEN 'drive' ELSE 'ocorrencias' END, arquivo_sha256, nome_arquivo,
           CASE WHEN fonte <> 'drive' AND estado = 'analisado' THEN 'cancelado' ELSE estado END,
           versao, relatorio, criado_em, criado_por, aplicado_em, aplicado_por
    FROM importacao_lote;
DROP TABLE importacao_lote;
ALTER TABLE importacao_lote_novo RENAME TO importacao_lote;
CREATE UNIQUE INDEX importacao_lote_arquivo ON importacao_lote (fonte, arquivo_sha256) WHERE estado <> 'cancelado';

-- ---------- de onde veio a ocorrência importada ----------
CREATE TABLE ocorrencia_importada (
    ocorrencia_id TEXT PRIMARY KEY REFERENCES ocorrencia (id),
    lote_id       TEXT NOT NULL REFERENCES importacao_lote (id),
    -- Linha do arquivo (1 = primeira).
    linha         INTEGER NOT NULL
) STRICT;
INSERT INTO ocorrencia_importada (ocorrencia_id, lote_id, linha)
    SELECT ocorrencia_id, lote_id, linha FROM ocorrencia_legado;
DROP TABLE ocorrencia_legado;

-- ---------- staging ----------
DROP TABLE importacao_linha;
DROP TABLE importacao_nome;

-- Uma linha por linha de dado do arquivo. A identidade, os tipos e o "já existe" são
-- recalculados contra o banco a cada prévia; aqui ficam o dado lido e as decisões.
CREATE TABLE importacao_linha (
    lote_id       TEXT NOT NULL REFERENCES importacao_lote (id),
    n             INTEGER NOT NULL,
    linha         INTEGER NOT NULL,
    bruto         TEXT NOT NULL,
    -- Como veio na coluna Pessoa, e a chave de identidade (`mat:`, `cpf:` ou `nome:`).
    pessoa        TEXT,
    pessoa_chave  TEXT,
    tipo_texto    TEXT,
    inicio        TEXT CHECK (inicio IS NULL OR date(inicio) = inicio),
    fim           TEXT CHECK (fim IS NULL OR date(fim) = fim),
    minutos       INTEGER,
    observacao    TEXT,
    -- Colunas Modalidade (texto) e Pago (`sim`, `nao` ou a data) como vieram: só valem em extra.
    modalidade    TEXT,
    pago          TEXT,
    decisao_modalidade TEXT,
    -- Coluna Fornecedor, como veio (extra de terceirizado; a pessoa pode ficar vazia).
    fornecedor    TEXT,
    -- Problema de leitura; a linha não entra.
    erro          TEXT,
    decisao       TEXT CHECK (decisao IN ('importar', 'ignorar')),
    resultado     TEXT CHECK (resultado IN ('novo', 'igual', 'ignorado')),
    ocorrencia_id TEXT REFERENCES ocorrencia (id),
    PRIMARY KEY (lote_id, n)
) STRICT;

-- Decisão por pessoa do arquivo sem correspondência única: escolher ou ignorar.
CREATE TABLE importacao_pessoa (
    lote_id   TEXT NOT NULL REFERENCES importacao_lote (id),
    chave     TEXT NOT NULL,
    acao      TEXT NOT NULL CHECK (acao IN ('pessoa', 'ignorar')),
    pessoa_id TEXT REFERENCES pessoa (id),
    CHECK ((acao = 'pessoa') = (pessoa_id IS NOT NULL)),
    PRIMARY KEY (lote_id, chave)
) STRICT;

-- Decisão por texto da coluna Fornecedor que não casa com um fornecedor cadastrado.
CREATE TABLE importacao_fornecedor (
    lote_id       TEXT NOT NULL REFERENCES importacao_lote (id),
    chave         TEXT NOT NULL,
    fornecedor_id TEXT NOT NULL REFERENCES fornecedor (id),
    PRIMARY KEY (lote_id, chave)
) STRICT;

-- Decisão por texto da coluna Tipo que não casa com um tipo cadastrado.
CREATE TABLE importacao_tipo (
    lote_id TEXT NOT NULL REFERENCES importacao_lote (id),
    chave   TEXT NOT NULL,
    tipo_id TEXT NOT NULL REFERENCES ocorrencia_tipo (id),
    PRIMARY KEY (lote_id, chave)
) STRICT;
