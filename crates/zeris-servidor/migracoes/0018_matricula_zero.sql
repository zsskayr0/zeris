-- Matrícula #0 (a fundadora), só por escolha manual: a sugestão continua começando em 1.
-- SQLite não altera CHECK: as tabelas são recriadas com cópia. Esta migração roda com as chaves
-- estrangeiras desligadas (procedimento do SQLite para recriar tabela com filhas) e o migrador
-- confere `foreign_key_check` antes do commit.

-- ---------- vínculo ----------
CREATE TABLE vinculo_nova (
    id                          TEXT PRIMARY KEY,
    pessoa_id                   TEXT NOT NULL REFERENCES pessoa (id),
    tipo                        TEXT NOT NULL CHECK (tipo IN ('clt', 'informal', 'contrato', 'externo_extra')),
    inicio                      TEXT CHECK (inicio IS NULL OR date(inicio) = inicio),
    encerramento                TEXT CHECK (encerramento IS NULL OR date(encerramento) = encerramento),
    encerramento_desconhecido   INTEGER NOT NULL DEFAULT 0 CHECK (encerramento_desconhecido IN (0, 1)),
    -- Com encerramento desconhecido: último dia em que se sabe que estava ativo.
    ultima_informacao           TEXT CHECK (ultima_informacao IS NULL OR date(ultima_informacao) = ultima_informacao),
    motivo_encerramento         TEXT,
    codigo_contabilidade        TEXT,
    -- Obrigatória no `contrato` (fisioterapia, nutrição, medicina…).
    especialidade               TEXT,
    versao                      INTEGER NOT NULL DEFAULT 1 CHECK (versao >= 1),
    criado_em                   TEXT NOT NULL,
    atualizado_em               TEXT NOT NULL,
    -- 0 só por escolha manual (a fundadora); a sugestão começa em 1.
    matricula                   INTEGER CHECK (matricula IS NULL OR matricula >= 0),
    inicio_atividades           TEXT CHECK (inicio_atividades IS NULL OR date(inicio_atividades) = inicio_atividades),
    primeiro_emprego            INTEGER CHECK (primeiro_emprego IS NULL OR primeiro_emprego IN (0, 1)),
    aso_data                    TEXT CHECK (aso_data IS NULL OR date(aso_data) = aso_data),
    sindicato_id                TEXT REFERENCES sindicato (id),
    contribuicao_situacao       TEXT NOT NULL DEFAULT 'nao_informado'
        CHECK (contribuicao_situacao IN ('autorizada', 'nao_autorizada', 'nao_informado')),
    contribuicao_valor_centavos INTEGER CHECK (contribuicao_valor_centavos IS NULL OR contribuicao_valor_centavos >= 0),
    contribuicao_percentual     INTEGER CHECK (contribuicao_percentual IS NULL OR contribuicao_percentual BETWEEN 0 AND 10000),
    contribuicao_observacao     TEXT,
    CHECK (tipo = 'externo_extra' OR inicio IS NOT NULL),
    CHECK (tipo <> 'contrato' OR length(trim(coalesce(especialidade, ''))) > 0),
    CHECK (encerramento IS NULL OR inicio IS NULL OR encerramento >= inicio),
    CHECK (NOT (encerramento IS NOT NULL AND encerramento_desconhecido = 1)),
    CHECK (encerramento_desconhecido = 0 OR ultima_informacao IS NOT NULL),
    CHECK (ultima_informacao IS NULL OR inicio IS NULL OR ultima_informacao >= inicio),
    CHECK (encerramento IS NULL OR length(trim(coalesce(motivo_encerramento, ''))) > 0)
) STRICT;
INSERT INTO vinculo_nova (id, pessoa_id, tipo, inicio, encerramento, encerramento_desconhecido, ultima_informacao,
        motivo_encerramento, codigo_contabilidade, especialidade, versao, criado_em, atualizado_em, matricula,
        inicio_atividades, primeiro_emprego, aso_data, sindicato_id, contribuicao_situacao,
        contribuicao_valor_centavos, contribuicao_percentual, contribuicao_observacao)
    SELECT id, pessoa_id, tipo, inicio, encerramento, encerramento_desconhecido, ultima_informacao,
        motivo_encerramento, codigo_contabilidade, especialidade, versao, criado_em, atualizado_em, matricula,
        inicio_atividades, primeiro_emprego, aso_data, sindicato_id, contribuicao_situacao,
        contribuicao_valor_centavos, contribuicao_percentual, contribuicao_observacao
    FROM vinculo;
DROP TABLE vinculo;
ALTER TABLE vinculo_nova RENAME TO vinculo;
CREATE INDEX vinculo_por_pessoa ON vinculo (pessoa_id);
CREATE UNIQUE INDEX vinculo_um_aberto_por_tipo ON vinculo (pessoa_id, tipo)
    WHERE encerramento IS NULL AND encerramento_desconhecido = 0;
CREATE UNIQUE INDEX vinculo_por_matricula ON vinculo (matricula);
CREATE TRIGGER vinculo_matricula_obrigatoria_ins BEFORE INSERT ON vinculo
WHEN NEW.matricula IS NULL AND NEW.tipo <> 'externo_extra'
BEGIN SELECT RAISE(ABORT, 'vínculo sem matrícula'); END;
CREATE TRIGGER vinculo_matricula_obrigatoria_upd BEFORE UPDATE OF matricula, tipo ON vinculo
WHEN NEW.matricula IS NULL AND NEW.tipo <> 'externo_extra'
BEGIN SELECT RAISE(ABORT, 'vínculo sem matrícula'); END;

-- ---------- atribuição de matrícula (0017) ----------
DROP VIEW matricula_em_uso;
CREATE TABLE matricula_atribuicao_nova (
    seq        INTEGER PRIMARY KEY AUTOINCREMENT,
    numero     INTEGER NOT NULL CHECK (numero >= 0),
    vinculo_id TEXT NOT NULL REFERENCES vinculo (id),
    usada_em   TEXT NOT NULL
) STRICT;
INSERT INTO matricula_atribuicao_nova (seq, numero, vinculo_id, usada_em)
    SELECT seq, numero, vinculo_id, usada_em FROM matricula_atribuicao;
DROP TABLE matricula_atribuicao;
ALTER TABLE matricula_atribuicao_nova RENAME TO matricula_atribuicao;
CREATE INDEX matricula_atribuicao_por_numero ON matricula_atribuicao (numero);
CREATE VIEW matricula_em_uso AS
    SELECT a.numero, a.vinculo_id, a.seq FROM matricula_atribuicao a
    WHERE NOT EXISTS (SELECT 1 FROM matricula_liberacao l WHERE l.atribuicao_seq = a.seq);
CREATE TRIGGER matricula_atribuicao_unica BEFORE INSERT ON matricula_atribuicao
WHEN EXISTS (SELECT 1 FROM matricula_em_uso WHERE numero = NEW.numero)
BEGIN SELECT RAISE(ABORT, 'matrícula em uso'); END;
CREATE TRIGGER matricula_atribuicao_sem_update BEFORE UPDATE ON matricula_atribuicao
BEGIN SELECT RAISE(ABORT, 'matricula_atribuicao é append-only'); END;
CREATE TRIGGER matricula_atribuicao_sem_delete BEFORE DELETE ON matricula_atribuicao
BEGIN SELECT RAISE(ABORT, 'matricula_atribuicao é append-only'); END;
