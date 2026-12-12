-- Matrícula histórica: a correção libera o número anterior (ele nunca foi válido).
-- Desligamento, mescla e readmissão não liberam. `matricula_usada` (0007) fica congelada como
-- histórico; o registro passa a ser estas duas tabelas append-only.
CREATE TABLE matricula_atribuicao (
    seq        INTEGER PRIMARY KEY AUTOINCREMENT,
    numero     INTEGER NOT NULL CHECK (numero >= 1),
    vinculo_id TEXT NOT NULL REFERENCES vinculo (id),
    usada_em   TEXT NOT NULL
) STRICT;
CREATE INDEX matricula_atribuicao_por_numero ON matricula_atribuicao (numero);

CREATE TABLE matricula_liberacao (
    atribuicao_seq INTEGER PRIMARY KEY REFERENCES matricula_atribuicao (seq),
    liberada_em    TEXT NOT NULL
) STRICT;

-- Números em uso: atribuídos e não liberados.
CREATE VIEW matricula_em_uso AS
    SELECT a.numero, a.vinculo_id, a.seq FROM matricula_atribuicao a
    WHERE NOT EXISTS (SELECT 1 FROM matricula_liberacao l WHERE l.atribuicao_seq = a.seq);

INSERT INTO matricula_atribuicao (numero, vinculo_id, usada_em)
    SELECT numero, vinculo_id, usada_em FROM matricula_usada ORDER BY usada_em, numero;
-- Correções feitas antes desta regra: o número de que o vínculo saiu fica livre.
INSERT INTO matricula_liberacao (atribuicao_seq, liberada_em)
    SELECT a.seq, strftime('%Y-%m-%dT%H:%M:%fZ', 'now') FROM matricula_atribuicao a JOIN vinculo v ON v.id = a.vinculo_id
    WHERE v.matricula IS NULL OR v.matricula <> a.numero;

CREATE TRIGGER matricula_atribuicao_unica BEFORE INSERT ON matricula_atribuicao
WHEN EXISTS (SELECT 1 FROM matricula_em_uso WHERE numero = NEW.numero)
BEGIN SELECT RAISE(ABORT, 'matrícula em uso'); END;
CREATE TRIGGER matricula_atribuicao_sem_update BEFORE UPDATE ON matricula_atribuicao
BEGIN SELECT RAISE(ABORT, 'matricula_atribuicao é append-only'); END;
CREATE TRIGGER matricula_atribuicao_sem_delete BEFORE DELETE ON matricula_atribuicao
BEGIN SELECT RAISE(ABORT, 'matricula_atribuicao é append-only'); END;
CREATE TRIGGER matricula_liberacao_sem_update BEFORE UPDATE ON matricula_liberacao
BEGIN SELECT RAISE(ABORT, 'matricula_liberacao é append-only'); END;
CREATE TRIGGER matricula_liberacao_sem_delete BEFORE DELETE ON matricula_liberacao
BEGIN SELECT RAISE(ABORT, 'matricula_liberacao é append-only'); END;
