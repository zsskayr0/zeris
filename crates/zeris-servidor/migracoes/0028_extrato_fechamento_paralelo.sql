-- F4, fatia 2 (D41, D43).

-- ---------- D41: o fechamento aprovado grava VA, VT e adiantamento no extrato ----------
-- Os lançamentos do fechamento são o resultado do mês, não um depósito feito: ficam marcados
-- para não se confundirem com o que foi lançado à mão.
ALTER TABLE lancamento ADD COLUMN origem TEXT NOT NULL DEFAULT 'manual' CHECK (origem IN ('manual', 'fechamento'));
ALTER TABLE lancamento ADD COLUMN fechamento_versao INTEGER
    CHECK (fechamento_versao IS NULL OR fechamento_versao >= 1);

-- ---------- D43: competência em paralelo ----------
-- O XLSX enviado vira blob; as duas abas ficam como células já calculadas (JSON), e a leitura
-- das colunas é feita na hora. Só existe em produção (dados reais).
CREATE TABLE paralelo_arquivo (
    id             TEXT PRIMARY KEY,
    competencia    TEXT NOT NULL CHECK (competencia GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]'),
    arquivo_sha256 TEXT NOT NULL REFERENCES blob (sha256),
    nome_arquivo   TEXT,
    conteudo       TEXT NOT NULL CHECK (json_valid(conteudo)),
    criado_em      TEXT NOT NULL,
    criado_por     TEXT NOT NULL REFERENCES usuario (id)
) STRICT;
CREATE INDEX paralelo_arquivo_por_competencia ON paralelo_arquivo (competencia, criado_em);

-- Rótulo de cabeçalho escolhido à mão para um campo, lembrado para as próximas planilhas.
CREATE TABLE paralelo_coluna (
    beneficio TEXT NOT NULL CHECK (beneficio IN ('va', 'vt')),
    campo     TEXT NOT NULL,
    rotulo    TEXT NOT NULL,
    PRIMARY KEY (beneficio, campo)
) STRICT;

-- Nome da planilha casado à mão; `pessoa_id` nulo = linha que não é de funcionário (ignorar).
CREATE TABLE paralelo_casamento (
    nome_busca TEXT PRIMARY KEY,
    pessoa_id  TEXT REFERENCES pessoa (id)
) STRICT;

-- Classificação de uma diferença. Vale enquanto os dois valores comparados forem os mesmos.
CREATE TABLE paralelo_classificacao (
    competencia TEXT NOT NULL,
    pessoa_id   TEXT NOT NULL REFERENCES pessoa (id),
    beneficio   TEXT NOT NULL CHECK (beneficio IN ('va', 'vt')),
    componente  TEXT NOT NULL,
    planilha    INTEGER NOT NULL,
    zeris       INTEGER NOT NULL,
    classe      TEXT NOT NULL CHECK (classe IN ('bug_zeris', 'bug_planilha', 'ajuste_manual', 'regra_nova')),
    texto       TEXT NOT NULL CHECK (length(texto) BETWEEN 1 AND 200),
    criado_em   TEXT NOT NULL,
    criado_por  TEXT NOT NULL REFERENCES usuario (id),
    PRIMARY KEY (competencia, pessoa_id, beneficio, componente)
) STRICT;
