-- F2, fatia 1: grade de ocorrências (nível 1), dias por competência, extras (D31), fornecedor
-- e parâmetros com vigência só para os valores de extra (ADR 0007).
-- Nada é calculado aqui: VA, VT, folha e a base do "dia comum" ficam para a F3.

-- ---------- fornecedor (terceirizado, D31): o nome fica nos dados, nunca no código ----------
CREATE TABLE fornecedor (
    id            TEXT PRIMARY KEY,
    nome          TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(trim(nome)) > 0),
    documento     TEXT,
    contato       TEXT,
    ativo         INTEGER NOT NULL DEFAULT 1 CHECK (ativo IN (0, 1)),
    versao        INTEGER NOT NULL DEFAULT 1 CHECK (versao >= 1),
    criado_em     TEXT NOT NULL,
    atualizado_em TEXT NOT NULL
) STRICT;

-- ---------- parâmetros com vigência [inicio, fim) (ADR 0007, D18: nunca apagar valor anterior) ----------
-- A chave é um enum fechado no código (`parametros::Chave`). Dinheiro em centavos; percentual em 1/10000.
CREATE TABLE parametro (
    id        TEXT PRIMARY KEY,
    chave     TEXT NOT NULL CHECK (length(chave) > 0),
    valor     INTEGER NOT NULL CHECK (valor >= 0),
    inicio    TEXT NOT NULL CHECK (date(inicio) = inicio),
    fim       TEXT CHECK (fim IS NULL OR (date(fim) = fim AND fim > inicio)),
    motivo    TEXT,
    criado_em TEXT NOT NULL,
    criado_por TEXT REFERENCES usuario (id)
) STRICT;
CREATE UNIQUE INDEX parametro_por_inicio ON parametro (chave, inicio);
CREATE UNIQUE INDEX parametro_um_vigente ON parametro (chave) WHERE fim IS NULL;

-- Valores de D31, vigentes desde 07/12/2026.
INSERT INTO parametro (id, chave, valor, inicio, motivo, criado_em) VALUES
    ('01a25104-d193-7013-8013-000000000013', 'extra_interno_por_fora', 15000, '2026-12-07', 'D31', '2026-12-11T15:00:00.000Z'),
    ('01a25104-d194-7014-8014-000000000014', 'extra_externo_conhecido', 15000, '2026-12-07', 'D31', '2026-12-11T15:00:00.000Z'),
    ('01a25104-d195-7015-8015-000000000015', 'extra_externo_emergencia', 15000, '2026-12-07', 'D31', '2026-12-11T15:00:00.000Z'),
    ('01a25104-d196-7016-8016-000000000016', 'extra_terceirizado', 23000, '2026-12-07', 'D31', '2026-12-11T15:00:00.000Z'),
    ('01a25104-d197-7017-8017-000000000017', 'extra_interno_holerite_percentual', 6067, '2026-12-07', 'D31', '2026-12-11T15:00:00.000Z');

-- ---------- ocorrencia reconstruída ----------
-- Mudanças: `vinculo_id` passa a ser opcional (o extra terceirizado pode não ter pessoa; tem
-- fornecedor), e entram `fornecedor_id`, `cobre_ocorrencia_id`, `minutos` (falta parcial),
-- `dias_manuais` e `dias_derivados_em`.
-- Ordem para manter `foreign_keys` ligado: a filha `ocorrencia_ferias` sai primeiro e volta no fim.
CREATE TABLE ocorrencia_ferias_copia AS SELECT * FROM ocorrencia_ferias;
DROP TABLE ocorrencia_ferias;

CREATE TABLE ocorrencia_nova (
    id                  TEXT PRIMARY KEY,
    vinculo_id          TEXT REFERENCES vinculo (id),
    fornecedor_id       TEXT REFERENCES fornecedor (id),
    tipo_id             TEXT NOT NULL REFERENCES ocorrencia_tipo (id),
    inicio              TEXT NOT NULL CHECK (date(inicio) = inicio),
    fim                 TEXT CHECK (fim IS NULL OR (date(fim) = fim AND fim >= inicio)),
    -- Duração da falta parcial, em minutos.
    minutos             INTEGER CHECK (minutos IS NULL OR minutos BETWEEN 1 AND 1440),
    -- O extra cobre qual ausência (opcional). Conferido no código.
    cobre_ocorrencia_id TEXT,
    observacao          TEXT,
    origem              TEXT NOT NULL DEFAULT 'manual' CHECK (origem IN ('manual', 'legado_planilha', 'marqponto')),
    ref_externa         TEXT,
    -- 1 = os dias foram marcados à mão (sem escala, ou a escala não reflete a realidade).
    dias_manuais        INTEGER NOT NULL DEFAULT 0 CHECK (dias_manuais IN (0, 1)),
    -- Quando os dias foram derivados; nulo nas ocorrências anteriores a esta migração (o
    -- servidor deriva na partida).
    dias_derivados_em   TEXT,
    registrado_em       TEXT NOT NULL,
    registrado_por      TEXT REFERENCES usuario (id),
    versao              INTEGER NOT NULL DEFAULT 1 CHECK (versao >= 1),
    excluida_em         TEXT,
    CHECK (vinculo_id IS NOT NULL OR fornecedor_id IS NOT NULL)
) STRICT;
INSERT INTO ocorrencia_nova (id, vinculo_id, tipo_id, inicio, fim, observacao, origem, ref_externa,
                             registrado_em, registrado_por, versao, excluida_em)
    SELECT id, vinculo_id, tipo_id, inicio, fim, observacao, origem, ref_externa,
           registrado_em, registrado_por, versao, excluida_em
    FROM ocorrencia;
DROP TABLE ocorrencia;
ALTER TABLE ocorrencia_nova RENAME TO ocorrencia;
CREATE INDEX ocorrencia_por_vinculo ON ocorrencia (vinculo_id, inicio);
CREATE INDEX ocorrencia_por_inicio ON ocorrencia (inicio);
CREATE INDEX ocorrencia_por_cobre ON ocorrencia (cobre_ocorrencia_id) WHERE cobre_ocorrencia_id IS NOT NULL;

CREATE TABLE ocorrencia_ferias (
    ocorrencia_id     TEXT PRIMARY KEY REFERENCES ocorrencia (id),
    aquisitivo_inicio TEXT CHECK (aquisitivo_inicio IS NULL OR date(aquisitivo_inicio) = aquisitivo_inicio),
    aquisitivo_fim    TEXT CHECK (aquisitivo_fim IS NULL OR date(aquisitivo_fim) = aquisitivo_fim),
    dias              INTEGER CHECK (dias IS NULL OR dias >= 1),
    abono_pecuniario  INTEGER NOT NULL DEFAULT 0 CHECK (abono_pecuniario IN (0, 1)),
    CHECK (aquisitivo_inicio IS NULL OR aquisitivo_fim IS NULL OR aquisitivo_fim >= aquisitivo_inicio)
) STRICT;
INSERT INTO ocorrencia_ferias SELECT * FROM ocorrencia_ferias_copia;
DROP TABLE ocorrencia_ferias_copia;

-- ---------- dias ou plantões afetados, cada um na sua competência (D15) ----------
-- origem: `escala` (derivado), `manual` (marcado à mão) ou `periodo` (cada dia do período, nos
-- extras e no feriado trabalhado). O plantão noturno conta no dia em que começa.
CREATE TABLE ocorrencia_dia (
    ocorrencia_id TEXT NOT NULL REFERENCES ocorrencia (id),
    data          TEXT NOT NULL CHECK (date(data) = data),
    competencia   TEXT NOT NULL CHECK (competencia = substr(data, 1, 7)),
    origem        TEXT NOT NULL CHECK (origem IN ('escala', 'manual', 'periodo')),
    tipo          TEXT CHECK (tipo IS NULL OR tipo IN ('plantao', 'expediente')),
    equipe_codigo TEXT,
    hora_inicio   TEXT,
    hora_fim      TEXT,
    PRIMARY KEY (ocorrencia_id, data)
) STRICT;
CREATE INDEX ocorrencia_dia_por_competencia ON ocorrencia_dia (competencia);

-- ---------- dados do extra (D31) ----------
-- Interno no holerite: guarda só o percentual (o valor depende da base do "dia comum", pendente).
-- Os demais: valor em centavos, com o padrão do parâmetro; diferente do padrão exige motivo.
-- Pagamento: a pagar ou pago (sempre PIX); o lançamento financeiro é da F3.
CREATE TABLE ocorrencia_extra (
    ocorrencia_id  TEXT PRIMARY KEY REFERENCES ocorrencia (id),
    modalidade     TEXT NOT NULL CHECK (modalidade IN (
                       'interno_holerite', 'interno_por_fora', 'externo_conhecido', 'externo_emergencia',
                       'terceirizado')),
    valor_centavos INTEGER CHECK (valor_centavos IS NULL OR valor_centavos >= 0),
    percentual     INTEGER CHECK (percentual IS NULL OR percentual >= 0),
    parametro_id   TEXT REFERENCES parametro (id),
    padrao         INTEGER,
    valor_motivo   TEXT,
    pagamento      TEXT CHECK (pagamento IS NULL OR pagamento IN ('a_pagar', 'pago')),
    pago_em        TEXT CHECK (pago_em IS NULL OR date(pago_em) = pago_em),
    CHECK ((modalidade = 'interno_holerite') = (valor_centavos IS NULL)),
    CHECK ((modalidade = 'interno_holerite') = (percentual IS NOT NULL)),
    CHECK ((modalidade = 'interno_holerite') = (pagamento IS NULL)),
    CHECK ((pagamento = 'pago') = (pago_em IS NOT NULL) OR pagamento IS NULL)
) STRICT;

-- ---------- tipos iniciais [RECOMENDAÇÃO, editáveis pela Direção] ----------
-- Se já existir um tipo com o mesmo nome (criado à mão), fica o existente.
INSERT OR IGNORE INTO ocorrencia_tipo (id, nome, atalho, efeito, classe_sensibilidade, criado_em, atualizado_em) VALUES
    ('01a25104-d198-7018-8018-000000000018', 'Falta', 'F', 'falta', 'geral', '2026-12-11T15:00:00.000Z', '2026-12-11T15:00:00.000Z'),
    ('01a25104-d199-7019-8019-000000000019', 'Falta parcial', 'FP', 'falta_parcial', 'geral', '2026-12-11T15:00:00.000Z', '2026-12-11T15:00:00.000Z'),
    ('01a25104-d19a-701a-801a-00000000001a', 'Extra', 'E', 'extra', 'geral', '2026-12-11T15:00:00.000Z', '2026-12-11T15:00:00.000Z'),
    ('01a25104-d19b-701b-801b-00000000001b', 'Feriado trabalhado', 'FT', 'feriado_trabalhado', 'geral', '2026-12-11T15:00:00.000Z', '2026-12-11T15:00:00.000Z'),
    ('01a25104-d19c-701c-801c-00000000001c', 'Advertência', 'ADV', 'advertencia', 'disciplinar', '2026-12-11T15:00:00.000Z', '2026-12-11T15:00:00.000Z'),
    ('01a25104-d19d-701d-801d-00000000001d', 'Suspensão', 'SUS', 'suspensao', 'disciplinar', '2026-12-11T15:00:00.000Z', '2026-12-11T15:00:00.000Z'),
    ('01a25104-d19e-701e-801e-00000000001e', 'Anotação', 'N', 'anotacao', 'geral', '2026-12-11T15:00:00.000Z', '2026-12-11T15:00:00.000Z');
-- Atalho do Atestado (fatia 3), se ninguém deu outro.
UPDATE ocorrencia_tipo SET atalho = 'A'
    WHERE id = '01a25104-d192-7012-8012-000000000012' AND atalho IS NULL
      AND NOT EXISTS (SELECT 1 FROM ocorrencia_tipo WHERE atalho = 'A' COLLATE NOCASE);
