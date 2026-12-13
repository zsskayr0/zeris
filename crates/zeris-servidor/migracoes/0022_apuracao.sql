-- F3, fatia 2: o previsto de VA, VT e adiantamento por vínculo × competência (ADR 0006).
-- Nesta fatia só há rascunho; aprovar e congelar ficam para o fechamento (fatia 3).
--
-- - `valor_calculado`: o motor (nulo quando há pendência e nada foi calculado);
-- - `ajuste_centavos`: diferença manual, com motivo e autor; numa linha com pendência, é a
--   entrada manual do valor;
-- - `valor_final`: calculado + ajuste (nulo sem os dois);
-- - `memoria`: a conta estruturada (base, ocorrências com o mês, lançamentos, parâmetros
--   copiados com o id da vigência, versão da regra);
-- - `base_mudou`: recalcular mudou o valor de uma linha que tem ajuste (o ajuste é mantido).
CREATE TABLE apuracao_item (
    id              TEXT PRIMARY KEY,
    vinculo_id      TEXT NOT NULL REFERENCES vinculo (id),
    competencia     TEXT NOT NULL CHECK (competencia GLOB '[0-9][0-9][0-9][0-9]-[01][0-9]'),
    rubrica         TEXT NOT NULL CHECK (rubrica IN ('va', 'vt', 'adiantamento')),
    regra           TEXT NOT NULL CHECK (length(regra) BETWEEN 1 AND 40),
    estado          TEXT NOT NULL DEFAULT 'rascunho' CHECK (estado IN ('rascunho')),
    valor_calculado INTEGER,
    ajuste_centavos INTEGER,
    ajuste_motivo   TEXT CHECK (ajuste_motivo IS NULL OR length(trim(ajuste_motivo)) BETWEEN 1 AND 300),
    ajuste_por      TEXT REFERENCES usuario (id),
    ajuste_em       TEXT,
    valor_final     INTEGER GENERATED ALWAYS AS (
                        CASE WHEN valor_calculado IS NULL AND ajuste_centavos IS NULL THEN NULL
                             ELSE coalesce(valor_calculado, 0) + coalesce(ajuste_centavos, 0) END) VIRTUAL,
    memoria         TEXT NOT NULL CHECK (json_valid(memoria)),
    pendencias      TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(pendencias)),
    base_mudou      INTEGER NOT NULL DEFAULT 0 CHECK (base_mudou IN (0, 1)),
    versao          INTEGER NOT NULL DEFAULT 1 CHECK (versao >= 1),
    calculado_em    TEXT NOT NULL,
    calculado_por   TEXT NOT NULL REFERENCES usuario (id),
    CHECK ((ajuste_centavos IS NULL) = (ajuste_motivo IS NULL)
       AND (ajuste_centavos IS NULL) = (ajuste_por IS NULL)
       AND (ajuste_centavos IS NULL) = (ajuste_em IS NULL)),
    UNIQUE (vinculo_id, competencia, rubrica)
) STRICT;
CREATE INDEX apuracao_item_por_competencia ON apuracao_item (competencia);

-- A estratégia da base do 12x36 (`base_12x36_estrategia`: 1 = calendário, 2 = escala) não
-- tem valor inicial: a decisão é do usuário. Sem ela, o 12x36 fica com pendência.
