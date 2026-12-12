-- F2, fatia 1b: importação do Relatório Sentinela (D33/D34), em staging.
-- O arquivo original fica no armazém de blobs; o mesmo arquivo reabre o mesmo lote.
CREATE TABLE importacao_lote (
    id             TEXT PRIMARY KEY,
    fonte          TEXT NOT NULL CHECK (fonte IN ('sentinela')),
    arquivo_sha256 TEXT NOT NULL REFERENCES blob (sha256),
    nome_arquivo   TEXT,
    estado         TEXT NOT NULL CHECK (estado IN ('analisado', 'aplicado', 'cancelado')),
    versao         INTEGER NOT NULL DEFAULT 1,
    -- Decisão sobre a coluna "Pago" (D34, HIPÓTESE): 1 = marcar como pago sem data; 0 = não importar.
    pago_sem_data  INTEGER CHECK (pago_sem_data IN (0, 1)),
    -- Relatório da aplicação (JSON), guardado para consulta.
    relatorio      TEXT,
    criado_em      TEXT NOT NULL,
    criado_por     TEXT NOT NULL REFERENCES usuario (id),
    aplicado_em    TEXT,
    aplicado_por   TEXT REFERENCES usuario (id)
) STRICT;
CREATE UNIQUE INDEX importacao_lote_arquivo ON importacao_lote (fonte, arquivo_sha256) WHERE estado <> 'cancelado';

-- Uma linha por linha de dado da planilha. A identidade, os tipos e o "já importado" são
-- recalculados contra o banco a cada prévia; aqui ficam o dado lido e as decisões.
CREATE TABLE importacao_linha (
    lote_id       TEXT NOT NULL REFERENCES importacao_lote (id),
    n             INTEGER NOT NULL,
    aba           TEXT NOT NULL,
    linha         INTEGER NOT NULL,
    bruto         TEXT NOT NULL,
    data          TEXT CHECK (data IS NULL OR date(data) = data),
    nome          TEXT,
    nome_busca    TEXT,
    tipo_legado   TEXT,
    equipe        TEXT,
    pago          INTEGER CHECK (pago IN (0, 1)),
    -- Problema de leitura (data ou nome faltando); a linha não entra.
    erro          TEXT,
    -- Chave natural, vira `ocorrencia.ref_externa`.
    chave         TEXT NOT NULL,
    -- Decisão humana: `importar` (duplicata), `ignorar`, ou um tipo escolhido.
    decisao       TEXT CHECK (decisao IN ('importar', 'ignorar')),
    tipo_id       TEXT REFERENCES ocorrencia_tipo (id),
    resultado     TEXT CHECK (resultado IN ('novo', 'igual', 'ignorado')),
    ocorrencia_id TEXT REFERENCES ocorrencia (id),
    PRIMARY KEY (lote_id, n)
) STRICT;

-- Decisão por nome da planilha sem correspondência: escolher pessoa, criar externo ou ignorar.
CREATE TABLE importacao_nome (
    lote_id    TEXT NOT NULL REFERENCES importacao_lote (id),
    nome_busca TEXT NOT NULL,
    acao       TEXT NOT NULL CHECK (acao IN ('pessoa', 'externo', 'ignorar')),
    pessoa_id  TEXT REFERENCES pessoa (id),
    telefone   TEXT,
    pix_chave  TEXT,
    CHECK ((acao = 'pessoa') = (pessoa_id IS NOT NULL)),
    CHECK (acao <> 'externo' OR (telefone IS NOT NULL AND pix_chave IS NOT NULL)),
    PRIMARY KEY (lote_id, nome_busca)
) STRICT;

-- De onde veio a ocorrência importada ("legado, sem anexo") e o que a planilha dizia.
CREATE TABLE ocorrencia_legado (
    ocorrencia_id TEXT PRIMARY KEY REFERENCES ocorrencia (id),
    lote_id       TEXT NOT NULL REFERENCES importacao_lote (id),
    aba           TEXT NOT NULL,
    linha         INTEGER NOT NULL,
    tipo_legado   TEXT,
    equipe        TEXT,
    -- "Pago" = 1, sem data conhecida (D34, HIPÓTESE confirmada na prévia).
    pago          INTEGER CHECK (pago IN (0, 1))
) STRICT;

-- Importado não duplica: uma ocorrência viva por chave de origem.
CREATE UNIQUE INDEX ocorrencia_por_ref_externa ON ocorrencia (origem, ref_externa)
    WHERE ref_externa IS NOT NULL AND excluida_em IS NULL;
