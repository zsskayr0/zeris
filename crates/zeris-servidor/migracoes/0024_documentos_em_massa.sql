-- F4, fatia 1: importação de uma pasta de documentos e classificação em massa.

-- ---------- lote de importação: também da pasta do Drive ----------
-- A importação de pasta não tem "um arquivo original": `arquivo_sha256` passa a ser opcional
-- (continua obrigatório no Sentinela). Recria a tabela (chaves estrangeiras desligadas).
CREATE TABLE importacao_lote_novo (
    id             TEXT PRIMARY KEY,
    fonte          TEXT NOT NULL CHECK (fonte IN ('sentinela', 'drive')),
    arquivo_sha256 TEXT REFERENCES blob (sha256),
    nome_arquivo   TEXT,
    estado         TEXT NOT NULL CHECK (estado IN ('analisado', 'aplicado', 'cancelado')),
    versao         INTEGER NOT NULL DEFAULT 1,
    pago_sem_data  INTEGER CHECK (pago_sem_data IN (0, 1)),
    relatorio      TEXT,
    criado_em      TEXT NOT NULL,
    criado_por     TEXT NOT NULL REFERENCES usuario (id),
    aplicado_em    TEXT,
    aplicado_por   TEXT REFERENCES usuario (id),
    CHECK (fonte <> 'sentinela' OR arquivo_sha256 IS NOT NULL)
) STRICT;
INSERT INTO importacao_lote_novo
    SELECT id, fonte, arquivo_sha256, nome_arquivo, estado, versao, pago_sem_data, relatorio,
           criado_em, criado_por, aplicado_em, aplicado_por FROM importacao_lote;
DROP TABLE importacao_lote;
ALTER TABLE importacao_lote_novo RENAME TO importacao_lote;
CREATE UNIQUE INDEX importacao_lote_arquivo ON importacao_lote (fonte, arquivo_sha256) WHERE estado <> 'cancelado';

-- ---------- de onde veio o documento importado, e o que o importador sugere ----------
-- `pessoa_id` e `categoria_id` aqui são só SUGESTÃO: o documento fica "a classificar" até alguém
-- aceitar. (A coluna se chama `pessoa_id` para a mesclagem de cadastros levar a sugestão junto.)
CREATE TABLE documento_importado (
    documento_id  TEXT PRIMARY KEY REFERENCES documento (id),
    lote_id       TEXT NOT NULL REFERENCES importacao_lote (id),
    -- Caminho relativo à pasta importada, só como texto.
    caminho       TEXT NOT NULL,
    pessoa_id     TEXT REFERENCES pessoa (id),
    categoria_id  TEXT REFERENCES documento_categoria (id)
) STRICT;
CREATE INDEX documento_importado_por_lote ON documento_importado (lote_id);

-- ---------- classificação em massa, com desfazer ----------
CREATE TABLE documento_lote (
    id          TEXT PRIMARY KEY,
    tipo        TEXT NOT NULL CHECK (tipo IN ('aplicar', 'aceitar_sugestoes')),
    criado_em   TEXT NOT NULL,
    criado_por  TEXT NOT NULL REFERENCES usuario (id),
    desfeito_em TEXT,
    desfeito_por TEXT REFERENCES usuario (id)
) STRICT;

CREATE TABLE documento_lote_item (
    lote_id        TEXT NOT NULL REFERENCES documento_lote (id),
    documento_id   TEXT NOT NULL REFERENCES documento (id),
    pessoa_antes   TEXT REFERENCES pessoa (id),
    categoria_antes TEXT NOT NULL REFERENCES documento_categoria (id),
    classe_antes   TEXT NOT NULL,
    -- Versão do documento logo depois do lote: se mudou, desfazer recusa.
    versao_depois  INTEGER NOT NULL,
    PRIMARY KEY (lote_id, documento_id)
) STRICT;
