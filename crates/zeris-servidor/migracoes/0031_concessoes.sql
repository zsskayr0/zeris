-- D46: concessões da administração. Um livro só por acréscimo que o cálculo lê; revogar é uma
-- marca com motivo. O "ajustar com motivo" continua no item da apuração.

CREATE TABLE concessao (
    id              TEXT PRIMARY KEY,
    tipo            TEXT NOT NULL CHECK (tipo IN ('abono', 'dias', 'valor')),
    vinculo_id      TEXT NOT NULL REFERENCES vinculo (id),
    -- `dias` e `valor`; o abono vale pela ocorrência, em qualquer competência.
    competencia     TEXT,
    ocorrencia_id   TEXT REFERENCES ocorrencia (id),
    alcance         TEXT CHECK (alcance IS NULL OR alcance IN ('beneficios', 'folha', 'ambos')),
    -- `valor`: a rubrica ('va', 'vt', 'adiantamento') ou a medida da folha.
    alvo            TEXT,
    dias_va         INTEGER,
    dias_vt         INTEGER,
    -- `valor`: centavos (benefícios), minutos ou dias (folha); e o calculado na hora.
    valor           INTEGER,
    calculado       INTEGER,
    motivo          TEXT NOT NULL CHECK (length(trim(motivo)) BETWEEN 1 AND 300),
    por             TEXT NOT NULL REFERENCES usuario (id),
    em              TEXT NOT NULL,
    revogada_em     TEXT,
    revogada_por    TEXT REFERENCES usuario (id),
    revogada_motivo TEXT CHECK (revogada_motivo IS NULL OR length(trim(revogada_motivo)) BETWEEN 1 AND 300),
    CHECK ((tipo = 'abono') = (ocorrencia_id IS NOT NULL AND alcance IS NOT NULL)),
    CHECK ((tipo = 'abono') = (competencia IS NULL)),
    CHECK ((tipo = 'valor') = (alvo IS NOT NULL AND valor IS NOT NULL)),
    CHECK ((revogada_em IS NULL) = (revogada_por IS NULL) AND (revogada_em IS NULL) = (revogada_motivo IS NULL))
) STRICT;
CREATE INDEX concessao_por_competencia ON concessao (competencia, vinculo_id) WHERE revogada_em IS NULL;
CREATE INDEX concessao_por_ocorrencia ON concessao (ocorrencia_id) WHERE revogada_em IS NULL;

CREATE TRIGGER concessao_sem_delete BEFORE DELETE ON concessao
BEGIN SELECT RAISE(ABORT, 'concessão não se apaga: revogue'); END;
CREATE TRIGGER concessao_so_revoga BEFORE UPDATE ON concessao
WHEN OLD.revogada_em IS NOT NULL OR NEW.revogada_em IS NULL
     OR NEW.id <> OLD.id OR NEW.tipo <> OLD.tipo OR NEW.vinculo_id <> OLD.vinculo_id
     OR NEW.competencia IS NOT OLD.competencia OR NEW.ocorrencia_id IS NOT OLD.ocorrencia_id
     OR NEW.alcance IS NOT OLD.alcance OR NEW.alvo IS NOT OLD.alvo OR NEW.dias_va IS NOT OLD.dias_va
     OR NEW.dias_vt IS NOT OLD.dias_vt OR NEW.valor IS NOT OLD.valor OR NEW.calculado IS NOT OLD.calculado
     OR NEW.motivo <> OLD.motivo OR NEW.por <> OLD.por OR NEW.em <> OLD.em
BEGIN SELECT RAISE(ABORT, 'concessão só muda para ser revogada'); END;

-- "Conceder ajuste": a Direção sempre tem; o Administrativo, se a Direção der.
ALTER TABLE usuario ADD COLUMN concede_ajuste INTEGER NOT NULL DEFAULT 0 CHECK (concede_ajuste IN (0, 1));

-- O item cujo valor final veio de uma concessão.
ALTER TABLE apuracao_item ADD COLUMN concessao_id TEXT REFERENCES concessao (id);
