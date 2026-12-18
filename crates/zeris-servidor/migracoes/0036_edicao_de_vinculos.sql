-- D53: edição livre de vínculos. (1) CLT, informal e contrato da mesma pessoa nunca se sobrepõem
-- no tempo: sai o índice "um aberto por tipo" (que olhava só se estava aberto, nunca as datas) e
-- entram gatilhos que comparam os períodos (início e fim inclusive). Sem data de início não há como
-- saber se há sobreposição: só valem dois vínculos ambos em aberto. Um vínculo desligado sem
-- nenhuma data não cobre dia algum e não conta como sobreposto. Os gatilhos só olham gravações novas: o que já está no banco
-- e se sobrepõe continua como está, e só passa a ser recusado quando alguém mexer nas datas ou no
-- tipo de um dos dois. O externo de extra pode coexistir com qualquer um. (2) O motivo do
-- desligamento passa a ser opcional (o CHECK só recusa motivo em branco).
-- SQLite não altera CHECK: a tabela é recriada (chaves estrangeiras desligadas, como na 0030).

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
    CHECK (tipo <> 'contrato' OR length(trim(coalesce(especialidade, ''))) > 0),
    CHECK (encerramento IS NULL OR inicio IS NULL OR encerramento >= inicio),
    CHECK (NOT (encerramento IS NOT NULL AND encerramento_desconhecido = 1)),
    CHECK (ultima_informacao IS NULL OR inicio IS NULL OR ultima_informacao >= inicio),
    CHECK (motivo_encerramento IS NULL OR length(trim(motivo_encerramento)) > 0)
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
CREATE UNIQUE INDEX vinculo_por_matricula ON vinculo (matricula);
CREATE TRIGGER vinculo_matricula_obrigatoria_ins BEFORE INSERT ON vinculo
WHEN NEW.matricula IS NULL AND NEW.tipo <> 'externo_extra'
BEGIN SELECT RAISE(ABORT, 'vínculo sem matrícula'); END;
CREATE TRIGGER vinculo_matricula_obrigatoria_upd BEFORE UPDATE OF matricula, tipo ON vinculo
WHEN NEW.matricula IS NULL AND NEW.tipo <> 'externo_extra'
BEGIN SELECT RAISE(ABORT, 'vínculo sem matrícula'); END;
CREATE TRIGGER vinculo_sem_sobreposicao_ins BEFORE INSERT ON vinculo
WHEN NEW.tipo IN ('clt', 'informal', 'contrato') AND EXISTS (SELECT 1 FROM vinculo o
            WHERE o.pessoa_id = NEW.pessoa_id AND o.id <> NEW.id AND o.tipo IN ('clt', 'informal', 'contrato')
              AND ((CASE WHEN o.encerramento IS NOT NULL THEN o.encerramento WHEN o.encerramento_desconhecido = 1 THEN coalesce(o.ultima_informacao, '0000-01-01') ELSE '9999-12-31' END = '9999-12-31' AND CASE WHEN NEW.encerramento IS NOT NULL THEN NEW.encerramento WHEN NEW.encerramento_desconhecido = 1 THEN coalesce(NEW.ultima_informacao, '0000-01-01') ELSE '9999-12-31' END = '9999-12-31')
                   OR (NEW.inicio IS NOT NULL AND o.inicio IS NOT NULL
                       AND NEW.inicio <= CASE WHEN o.encerramento IS NOT NULL THEN o.encerramento WHEN o.encerramento_desconhecido = 1 THEN coalesce(o.ultima_informacao, '0000-01-01') ELSE '9999-12-31' END AND o.inicio <= CASE WHEN NEW.encerramento IS NOT NULL THEN NEW.encerramento WHEN NEW.encerramento_desconhecido = 1 THEN coalesce(NEW.ultima_informacao, '0000-01-01') ELSE '9999-12-31' END)))
BEGIN SELECT RAISE(ABORT, 'vínculos sobrepostos'); END;
CREATE TRIGGER vinculo_sem_sobreposicao_upd
BEFORE UPDATE OF pessoa_id, tipo, inicio, encerramento, encerramento_desconhecido, ultima_informacao ON vinculo
WHEN NEW.tipo IN ('clt', 'informal', 'contrato')
  AND (OLD.pessoa_id IS NOT NEW.pessoa_id OR OLD.tipo IS NOT NEW.tipo OR OLD.inicio IS NOT NEW.inicio
       OR OLD.encerramento IS NOT NEW.encerramento
       OR OLD.encerramento_desconhecido IS NOT NEW.encerramento_desconhecido
       OR OLD.ultima_informacao IS NOT NEW.ultima_informacao)
  AND EXISTS (SELECT 1 FROM vinculo o
            WHERE o.pessoa_id = NEW.pessoa_id AND o.id <> NEW.id AND o.tipo IN ('clt', 'informal', 'contrato')
              AND ((CASE WHEN o.encerramento IS NOT NULL THEN o.encerramento WHEN o.encerramento_desconhecido = 1 THEN coalesce(o.ultima_informacao, '0000-01-01') ELSE '9999-12-31' END = '9999-12-31' AND CASE WHEN NEW.encerramento IS NOT NULL THEN NEW.encerramento WHEN NEW.encerramento_desconhecido = 1 THEN coalesce(NEW.ultima_informacao, '0000-01-01') ELSE '9999-12-31' END = '9999-12-31')
                   OR (NEW.inicio IS NOT NULL AND o.inicio IS NOT NULL
                       AND NEW.inicio <= CASE WHEN o.encerramento IS NOT NULL THEN o.encerramento WHEN o.encerramento_desconhecido = 1 THEN coalesce(o.ultima_informacao, '0000-01-01') ELSE '9999-12-31' END AND o.inicio <= CASE WHEN NEW.encerramento IS NOT NULL THEN NEW.encerramento WHEN NEW.encerramento_desconhecido = 1 THEN coalesce(NEW.ultima_informacao, '0000-01-01') ELSE '9999-12-31' END)))
BEGIN SELECT RAISE(ABORT, 'vínculos sobrepostos'); END;

-- (3) Excluir um vínculo criado por engano precisa poder apagar a linha dele: as tabelas de
-- matrícula guardavam `vinculo_id` com chave estrangeira. O registro continua só de acréscimo
-- (sem alterar nem apagar), mas o número do vínculo excluído é liberado com uma `matricula_liberacao`.
CREATE TABLE matricula_usada_nova (
    numero     INTEGER PRIMARY KEY CHECK (numero >= 1),
    vinculo_id TEXT NOT NULL,
    usada_em   TEXT NOT NULL
) STRICT;
INSERT INTO matricula_usada_nova (numero, vinculo_id, usada_em) SELECT numero, vinculo_id, usada_em FROM matricula_usada;
DROP TABLE matricula_usada;
ALTER TABLE matricula_usada_nova RENAME TO matricula_usada;
CREATE TRIGGER matricula_usada_sem_update BEFORE UPDATE ON matricula_usada
BEGIN SELECT RAISE(ABORT, 'matricula_usada é append-only'); END;
CREATE TRIGGER matricula_usada_sem_delete BEFORE DELETE ON matricula_usada
BEGIN SELECT RAISE(ABORT, 'matricula_usada é append-only'); END;

DROP VIEW matricula_em_uso;
CREATE TABLE matricula_atribuicao_nova (
    seq        INTEGER PRIMARY KEY AUTOINCREMENT,
    numero     INTEGER NOT NULL CHECK (numero >= 0),
    vinculo_id TEXT NOT NULL,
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
