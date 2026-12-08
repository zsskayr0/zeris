-- F1, fatia 2: escala-base e "Agora" (arquitetura §4, tabelas 3 e 9, e §5).
-- Só para frente: nada das migrações anteriores é alterado.

-- ---------- líder da equipe, com vigência (tabela 9) ----------
-- A líder ou supervisora da equipe. Buracos são permitidos: equipe sem líder é um estado válido.
CREATE TABLE equipe_lider (
    id        TEXT PRIMARY KEY,
    equipe_id TEXT NOT NULL REFERENCES equipe (id),
    inicio    TEXT NOT NULL CHECK (date(inicio) = inicio),
    fim       TEXT CHECK (fim IS NULL OR (date(fim) = fim AND fim > inicio)),
    pessoa_id TEXT NOT NULL REFERENCES pessoa (id)
) STRICT;
CREATE INDEX equipe_lider_por_equipe ON equipe_lider (equipe_id, inicio);
CREATE INDEX equipe_lider_por_pessoa ON equipe_lider (pessoa_id);
CREATE TRIGGER equipe_lider_sem_sobreposicao_ins BEFORE INSERT ON equipe_lider
WHEN EXISTS (SELECT 1 FROM equipe_lider o WHERE o.equipe_id = NEW.equipe_id
    AND o.inicio < coalesce(NEW.fim, '9999-12-31') AND NEW.inicio < coalesce(o.fim, '9999-12-31'))
BEGIN SELECT RAISE(ABORT, 'vigência sobreposta em equipe_lider'); END;
CREATE TRIGGER equipe_lider_sem_sobreposicao_upd BEFORE UPDATE OF equipe_id, inicio, fim ON equipe_lider
WHEN EXISTS (SELECT 1 FROM equipe_lider o WHERE o.equipe_id = NEW.equipe_id AND o.id <> NEW.id
    AND o.inicio < coalesce(NEW.fim, '9999-12-31') AND NEW.inicio < coalesce(o.fim, '9999-12-31'))
BEGIN SELECT RAISE(ABORT, 'vigência sobreposta em equipe_lider'); END;

-- ---------- adicionais do vínculo, com vigência por tipo (tabela 3) ----------
-- Só registro. [PENDENTE: o cálculo de cada adicional é regra trabalhista ou da casa e fica
-- para a F3, verificado com fonte apropriada.] `parametros` é texto livre (ex.: o grau da
-- insalubridade, como a casa informa).
CREATE TABLE vinculo_adicional (
    id            TEXT PRIMARY KEY,
    vinculo_id    TEXT NOT NULL REFERENCES vinculo (id),
    tipo          TEXT NOT NULL CHECK (tipo IN ('insalubridade', 'quinquenio', 'salario_familia', 'adiantamento')),
    parametros    TEXT,
    observacao    TEXT,
    inicio        TEXT NOT NULL CHECK (date(inicio) = inicio),
    fim           TEXT CHECK (fim IS NULL OR (date(fim) = fim AND fim > inicio)),
    versao        INTEGER NOT NULL DEFAULT 1 CHECK (versao >= 1),
    criado_em     TEXT NOT NULL,
    atualizado_em TEXT NOT NULL
) STRICT;
CREATE INDEX vinculo_adicional_por_vinculo ON vinculo_adicional (vinculo_id, tipo, inicio);
CREATE TRIGGER vinculo_adicional_sem_sobreposicao_ins BEFORE INSERT ON vinculo_adicional
WHEN EXISTS (SELECT 1 FROM vinculo_adicional o WHERE o.vinculo_id = NEW.vinculo_id AND o.tipo = NEW.tipo
    AND o.inicio < coalesce(NEW.fim, '9999-12-31') AND NEW.inicio < coalesce(o.fim, '9999-12-31'))
BEGIN SELECT RAISE(ABORT, 'vigência sobreposta em vinculo_adicional'); END;
CREATE TRIGGER vinculo_adicional_sem_sobreposicao_upd BEFORE UPDATE OF vinculo_id, tipo, inicio, fim ON vinculo_adicional
WHEN EXISTS (SELECT 1 FROM vinculo_adicional o WHERE o.vinculo_id = NEW.vinculo_id AND o.tipo = NEW.tipo
    AND o.id <> NEW.id
    AND o.inicio < coalesce(NEW.fim, '9999-12-31') AND NEW.inicio < coalesce(o.fim, '9999-12-31'))
BEGIN SELECT RAISE(ABORT, 'vigência sobreposta em vinculo_adicional'); END;

-- ---------- feriados (§5) ----------
-- Mantidos pela Direção, com auditoria. Nenhum é pré-carregado: os nacionais fixos são só
-- sugeridos pela API, com a lei citada, e entram quando a Direção confirma.
CREATE TABLE feriado (
    id            TEXT PRIMARY KEY,
    data          TEXT NOT NULL CHECK (date(data) = data),
    nome          TEXT NOT NULL COLLATE NOCASE CHECK (length(trim(nome)) BETWEEN 1 AND 120),
    abrangencia   TEXT NOT NULL CHECK (abrangencia IN ('nacional', 'estadual', 'municipal')),
    versao        INTEGER NOT NULL DEFAULT 1 CHECK (versao >= 1),
    criado_em     TEXT NOT NULL,
    atualizado_em TEXT NOT NULL,
    UNIQUE (data, nome)
) STRICT;
CREATE INDEX feriado_por_data ON feriado (data);
