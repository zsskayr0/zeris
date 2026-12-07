-- 0006 — Pessoas e vínculos (F1, fatia 1): pessoa, vínculo, cargos, equipes e as vigências
-- `vinculo_cargo`, `vinculo_escala`, `vinculo_salario_excecao`, `cargo_salario` e `equipe_ancora`.
-- Só para frente: depois de aplicada em qualquer banco, esta migração não é mais editada.
--
-- Vigência: `[inicio, fim)`, `fim` nulo = vigente, datas `YYYY-MM-DD`. Cada tabela com vigência
-- tem dois triggers que recusam sobreposição na mesma série (mesmo dono). O servidor valida
-- antes com o helper de vigência; os triggers são a última barreira.

-- Identidade estável. Sem vigência: alterações ficam na auditoria (ADR 0004/0005).
CREATE TABLE pessoa (
    id              TEXT PRIMARY KEY,
    nome            TEXT NOT NULL CHECK (length(trim(nome)) > 0),
    -- Nome, nome social e apelido sem acento e em minúsculas, para a busca.
    nome_busca      TEXT NOT NULL,
    nome_social     TEXT,
    apelido         TEXT,
    data_nascimento TEXT CHECK (data_nascimento IS NULL OR date(data_nascimento) = data_nascimento),
    -- 11 dígitos sem pontuação, dígito verificador conferido pelo servidor. Único quando presente.
    cpf             TEXT UNIQUE CHECK (cpf IS NULL OR (length(cpf) = 11 AND cpf NOT GLOB '*[^0-9]*')),
    rg              TEXT,
    telefone        TEXT,
    email           TEXT,
    endereco        TEXT,
    banco           TEXT,
    agencia         TEXT,
    conta           TEXT,
    pix_chave       TEXT,
    conta_situacao  TEXT,
    observacao      TEXT,
    -- Sobe a cada alteração; o PATCH compara para detectar conflito por campo.
    versao          INTEGER NOT NULL DEFAULT 1 CHECK (versao >= 1),
    -- Lápide de mesclagem (operação de uma fatia futura).
    mesclada_em     TEXT,
    mesclada_para   TEXT REFERENCES pessoa (id),
    criado_em       TEXT NOT NULL,
    atualizado_em   TEXT NOT NULL
) STRICT;
CREATE INDEX pessoa_por_nome ON pessoa (nome_busca);

CREATE TABLE cargo (
    id            TEXT PRIMARY KEY,
    nome          TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(trim(nome)) > 0),
    ativo         INTEGER NOT NULL DEFAULT 1 CHECK (ativo IN (0, 1)),
    criado_em     TEXT NOT NULL,
    atualizado_em TEXT NOT NULL
) STRICT;

-- Reajuste por cargo = uma linha nova.
CREATE TABLE cargo_salario (
    id             TEXT PRIMARY KEY,
    cargo_id       TEXT NOT NULL REFERENCES cargo (id),
    inicio         TEXT NOT NULL CHECK (date(inicio) = inicio),
    fim            TEXT CHECK (fim IS NULL OR (date(fim) = fim AND fim > inicio)),
    valor_centavos INTEGER NOT NULL CHECK (valor_centavos >= 0)
) STRICT;
CREATE INDEX cargo_salario_por_cargo ON cargo_salario (cargo_id, inicio);

-- Equipe de plantão. O código é estável (ex.: PL1D); o noturno atravessa a meia-noite.
CREATE TABLE equipe (
    id            TEXT PRIMARY KEY,
    codigo        TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(trim(codigo)) BETWEEN 1 AND 16),
    nome          TEXT,
    turno         TEXT NOT NULL CHECK (turno IN ('D', 'N')),
    hora_inicio   TEXT NOT NULL CHECK (hora_inicio GLOB '[0-2][0-9]:[0-5][0-9]' AND hora_inicio <= '23:59'),
    hora_fim      TEXT NOT NULL CHECK (hora_fim GLOB '[0-2][0-9]:[0-5][0-9]' AND hora_fim <= '23:59'),
    ciclo         TEXT NOT NULL DEFAULT '12x36' CHECK (ciclo IN ('12x36')),
    ativa         INTEGER NOT NULL DEFAULT 1 CHECK (ativa IN (0, 1)),
    criado_em     TEXT NOT NULL,
    atualizado_em TEXT NOT NULL
) STRICT;

-- Paridade = (data − âncora) mod 2. Nunca se guarda "par/ímpar".
CREATE TABLE equipe_ancora (
    id          TEXT PRIMARY KEY,
    equipe_id   TEXT NOT NULL REFERENCES equipe (id),
    inicio      TEXT NOT NULL CHECK (date(inicio) = inicio),
    fim         TEXT CHECK (fim IS NULL OR (date(fim) = fim AND fim > inicio)),
    data_ancora TEXT NOT NULL CHECK (date(data_ancora) = data_ancora)
) STRICT;
CREATE INDEX equipe_ancora_por_equipe ON equipe_ancora (equipe_id, inicio);

-- Relação de trabalho. `encerramento` é o último dia do vínculo (inclusive).
CREATE TABLE vinculo (
    id                        TEXT PRIMARY KEY,
    pessoa_id                 TEXT NOT NULL REFERENCES pessoa (id),
    tipo                      TEXT NOT NULL CHECK (tipo IN ('clt', 'informal', 'contrato', 'externo_extra')),
    inicio                    TEXT CHECK (inicio IS NULL OR date(inicio) = inicio),
    encerramento              TEXT CHECK (encerramento IS NULL OR date(encerramento) = encerramento),
    encerramento_desconhecido INTEGER NOT NULL DEFAULT 0 CHECK (encerramento_desconhecido IN (0, 1)),
    -- Com encerramento desconhecido: último dia em que se sabe que estava ativo.
    ultima_informacao         TEXT CHECK (ultima_informacao IS NULL OR date(ultima_informacao) = ultima_informacao),
    motivo_encerramento       TEXT,
    matricula                 TEXT,
    -- Obrigatória no `contrato` (fisioterapia, nutrição, medicina…).
    especialidade             TEXT,
    versao                    INTEGER NOT NULL DEFAULT 1 CHECK (versao >= 1),
    criado_em                 TEXT NOT NULL,
    atualizado_em             TEXT NOT NULL,
    CHECK (tipo = 'externo_extra' OR inicio IS NOT NULL),
    CHECK (tipo <> 'contrato' OR length(trim(coalesce(especialidade, ''))) > 0),
    CHECK (encerramento IS NULL OR inicio IS NULL OR encerramento >= inicio),
    CHECK (NOT (encerramento IS NOT NULL AND encerramento_desconhecido = 1)),
    CHECK (encerramento_desconhecido = 0 OR ultima_informacao IS NOT NULL),
    CHECK (ultima_informacao IS NULL OR inicio IS NULL OR ultima_informacao >= inicio),
    CHECK (encerramento IS NULL OR length(trim(coalesce(motivo_encerramento, ''))) > 0)
) STRICT;
CREATE INDEX vinculo_por_pessoa ON vinculo (pessoa_id);
-- No máximo um vínculo aberto por pessoa e tipo.
CREATE UNIQUE INDEX vinculo_um_aberto_por_tipo ON vinculo (pessoa_id, tipo)
    WHERE encerramento IS NULL AND encerramento_desconhecido = 0;

-- Sem buracos durante o vínculo (conferido pelo servidor).
CREATE TABLE vinculo_cargo (
    id         TEXT PRIMARY KEY,
    vinculo_id TEXT NOT NULL REFERENCES vinculo (id),
    inicio     TEXT NOT NULL CHECK (date(inicio) = inicio),
    fim        TEXT CHECK (fim IS NULL OR (date(fim) = fim AND fim > inicio)),
    cargo_id   TEXT NOT NULL REFERENCES cargo (id)
) STRICT;
CREATE INDEX vinculo_cargo_por_vinculo ON vinculo_cargo (vinculo_id, inicio);

-- Tipo de escala, equipe e turno mudam juntos. Só o plantão 12x36 tem equipe.
CREATE TABLE vinculo_escala (
    id          TEXT PRIMARY KEY,
    vinculo_id  TEXT NOT NULL REFERENCES vinculo (id),
    inicio      TEXT NOT NULL CHECK (date(inicio) = inicio),
    fim         TEXT CHECK (fim IS NULL OR (date(fim) = fim AND fim > inicio)),
    tipo_escala TEXT NOT NULL CHECK (tipo_escala IN ('expediente_5x2', 'plantao_12x36', 'jornada_programada')),
    equipe_id   TEXT REFERENCES equipe (id),
    turno       TEXT CHECK (turno IS NULL OR turno IN ('D', 'N')),
    CHECK ((tipo_escala = 'plantao_12x36') = (equipe_id IS NOT NULL))
) STRICT;
CREATE INDEX vinculo_escala_por_vinculo ON vinculo_escala (vinculo_id, inicio);
CREATE INDEX vinculo_escala_por_equipe ON vinculo_escala (equipe_id);

-- Salário individual, raro (D8). Intervalos vazios são normais: sem exceção vale o do cargo.
CREATE TABLE vinculo_salario_excecao (
    id             TEXT PRIMARY KEY,
    vinculo_id     TEXT NOT NULL REFERENCES vinculo (id),
    inicio         TEXT NOT NULL CHECK (date(inicio) = inicio),
    fim            TEXT CHECK (fim IS NULL OR (date(fim) = fim AND fim > inicio)),
    valor_centavos INTEGER NOT NULL CHECK (valor_centavos >= 0),
    motivo         TEXT
) STRICT;
CREATE INDEX vinculo_salario_excecao_por_vinculo ON vinculo_salario_excecao (vinculo_id, inicio);

-- ---------- não sobreposição ----------

CREATE TRIGGER cargo_salario_sem_sobreposicao_ins BEFORE INSERT ON cargo_salario
WHEN EXISTS (SELECT 1 FROM cargo_salario o WHERE o.cargo_id = NEW.cargo_id
    AND o.inicio < coalesce(NEW.fim, '9999-12-31') AND NEW.inicio < coalesce(o.fim, '9999-12-31'))
BEGIN SELECT RAISE(ABORT, 'vigência sobreposta em cargo_salario'); END;
CREATE TRIGGER cargo_salario_sem_sobreposicao_upd BEFORE UPDATE OF cargo_id, inicio, fim ON cargo_salario
WHEN EXISTS (SELECT 1 FROM cargo_salario o WHERE o.cargo_id = NEW.cargo_id AND o.id <> NEW.id
    AND o.inicio < coalesce(NEW.fim, '9999-12-31') AND NEW.inicio < coalesce(o.fim, '9999-12-31'))
BEGIN SELECT RAISE(ABORT, 'vigência sobreposta em cargo_salario'); END;

CREATE TRIGGER equipe_ancora_sem_sobreposicao_ins BEFORE INSERT ON equipe_ancora
WHEN EXISTS (SELECT 1 FROM equipe_ancora o WHERE o.equipe_id = NEW.equipe_id
    AND o.inicio < coalesce(NEW.fim, '9999-12-31') AND NEW.inicio < coalesce(o.fim, '9999-12-31'))
BEGIN SELECT RAISE(ABORT, 'vigência sobreposta em equipe_ancora'); END;
CREATE TRIGGER equipe_ancora_sem_sobreposicao_upd BEFORE UPDATE OF equipe_id, inicio, fim ON equipe_ancora
WHEN EXISTS (SELECT 1 FROM equipe_ancora o WHERE o.equipe_id = NEW.equipe_id AND o.id <> NEW.id
    AND o.inicio < coalesce(NEW.fim, '9999-12-31') AND NEW.inicio < coalesce(o.fim, '9999-12-31'))
BEGIN SELECT RAISE(ABORT, 'vigência sobreposta em equipe_ancora'); END;

CREATE TRIGGER vinculo_cargo_sem_sobreposicao_ins BEFORE INSERT ON vinculo_cargo
WHEN EXISTS (SELECT 1 FROM vinculo_cargo o WHERE o.vinculo_id = NEW.vinculo_id
    AND o.inicio < coalesce(NEW.fim, '9999-12-31') AND NEW.inicio < coalesce(o.fim, '9999-12-31'))
BEGIN SELECT RAISE(ABORT, 'vigência sobreposta em vinculo_cargo'); END;
CREATE TRIGGER vinculo_cargo_sem_sobreposicao_upd BEFORE UPDATE OF vinculo_id, inicio, fim ON vinculo_cargo
WHEN EXISTS (SELECT 1 FROM vinculo_cargo o WHERE o.vinculo_id = NEW.vinculo_id AND o.id <> NEW.id
    AND o.inicio < coalesce(NEW.fim, '9999-12-31') AND NEW.inicio < coalesce(o.fim, '9999-12-31'))
BEGIN SELECT RAISE(ABORT, 'vigência sobreposta em vinculo_cargo'); END;

CREATE TRIGGER vinculo_escala_sem_sobreposicao_ins BEFORE INSERT ON vinculo_escala
WHEN EXISTS (SELECT 1 FROM vinculo_escala o WHERE o.vinculo_id = NEW.vinculo_id
    AND o.inicio < coalesce(NEW.fim, '9999-12-31') AND NEW.inicio < coalesce(o.fim, '9999-12-31'))
BEGIN SELECT RAISE(ABORT, 'vigência sobreposta em vinculo_escala'); END;
CREATE TRIGGER vinculo_escala_sem_sobreposicao_upd BEFORE UPDATE OF vinculo_id, inicio, fim ON vinculo_escala
WHEN EXISTS (SELECT 1 FROM vinculo_escala o WHERE o.vinculo_id = NEW.vinculo_id AND o.id <> NEW.id
    AND o.inicio < coalesce(NEW.fim, '9999-12-31') AND NEW.inicio < coalesce(o.fim, '9999-12-31'))
BEGIN SELECT RAISE(ABORT, 'vigência sobreposta em vinculo_escala'); END;

CREATE TRIGGER vinculo_salario_excecao_sem_sobreposicao_ins BEFORE INSERT ON vinculo_salario_excecao
WHEN EXISTS (SELECT 1 FROM vinculo_salario_excecao o WHERE o.vinculo_id = NEW.vinculo_id
    AND o.inicio < coalesce(NEW.fim, '9999-12-31') AND NEW.inicio < coalesce(o.fim, '9999-12-31'))
BEGIN SELECT RAISE(ABORT, 'vigência sobreposta em vinculo_salario_excecao'); END;
CREATE TRIGGER vinculo_salario_excecao_sem_sobreposicao_upd BEFORE UPDATE OF vinculo_id, inicio, fim ON vinculo_salario_excecao
WHEN EXISTS (SELECT 1 FROM vinculo_salario_excecao o WHERE o.vinculo_id = NEW.vinculo_id AND o.id <> NEW.id
    AND o.inicio < coalesce(NEW.fim, '9999-12-31') AND NEW.inicio < coalesce(o.fim, '9999-12-31'))
BEGIN SELECT RAISE(ABORT, 'vigência sobreposta em vinculo_salario_excecao'); END;
