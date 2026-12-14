-- F3, fatia 3: fechamento da competência (ADR 0008) e pendência de compensação (ADR 0006).
--
-- - Sem linha em `fechamento`, a competência está em rascunho (a apuração recalcula ao vivo).
-- - Aprovar grava a v1 em `fechamento_versao`: o snapshot de todos os itens, com a memória de
--   cálculo, em JSON canônico e com o hash SHA-256. O snapshot é imutável (trigger).
-- - Deriva: depois de aprovada, o cálculo ao vivo é comparado com o snapshot. Cada item
--   resolvido fica em `deriva_resolucao` (retificada numa versão nova ou levada para M+1).
-- - Retificar uma competência já enviada gera `pendencia_compensacao` (versão nova − versão
--   aprovada anterior).
--   Nada se compensa sozinho: a Direção lança (natureza `compensacao`) ou dispensa com motivo.
--
-- `lancamento` é recriada para aceitar a natureza `compensacao` (SQLite não altera CHECK).
-- Roda com as chaves estrangeiras desligadas; o migrador confere `foreign_key_check`.

-- ---------- lancamento com a natureza `compensacao` ----------
CREATE TABLE lancamento_nova (
    id             TEXT PRIMARY KEY,
    vinculo_id     TEXT REFERENCES vinculo (id),
    fornecedor_id  TEXT REFERENCES fornecedor (id),
    natureza       TEXT NOT NULL CHECK (natureza IN (
                       'credito_va', 'credito_vt', 'adiantamento', 'valor_depositado', 'vale_antecipado',
                       'diferenca_deposito', 'desconto_marmita', 'extra_holerite', 'extra_por_fora',
                       'pagamento_contratado', 'compensacao')),
    meio           TEXT NOT NULL CHECK (meio IN ('flash', 'gvbus', 'holerite', 'pix', 'dinheiro')),
    competencia    TEXT NOT NULL CHECK (competencia GLOB '[0-9][0-9][0-9][0-9]-[0-1][0-9]'
                       AND substr(competencia, 6, 2) BETWEEN '01' AND '12'),
    data           TEXT NOT NULL CHECK (date(data) = data),
    valor_centavos INTEGER NOT NULL CHECK (valor_centavos <> 0),
    documento_id   TEXT REFERENCES documento (id),
    observacao     TEXT CHECK (observacao IS NULL OR length(observacao) <= 500),
    estorno_de     TEXT REFERENCES lancamento (id),
    criado_em      TEXT NOT NULL,
    criado_por     TEXT NOT NULL REFERENCES usuario (id),
    CHECK ((vinculo_id IS NULL) <> (fornecedor_id IS NULL)),
    -- A compensação é sempre de uma pessoa.
    CHECK (natureza <> 'compensacao' OR vinculo_id IS NOT NULL)
) STRICT;
INSERT INTO lancamento_nova (id, vinculo_id, fornecedor_id, natureza, meio, competencia, data, valor_centavos,
                             documento_id, observacao, estorno_de, criado_em, criado_por)
SELECT id, vinculo_id, fornecedor_id, natureza, meio, competencia, data, valor_centavos,
       documento_id, observacao, estorno_de, criado_em, criado_por
  FROM lancamento;
DROP TABLE lancamento;
ALTER TABLE lancamento_nova RENAME TO lancamento;
CREATE INDEX lancamento_por_vinculo ON lancamento (vinculo_id, competencia);
CREATE INDEX lancamento_por_fornecedor ON lancamento (fornecedor_id, competencia);
CREATE UNIQUE INDEX lancamento_um_estorno ON lancamento (estorno_de) WHERE estorno_de IS NOT NULL;
CREATE TRIGGER lancamento_estorno_valido BEFORE INSERT ON lancamento
WHEN NEW.estorno_de IS NOT NULL AND NOT EXISTS (
    SELECT 1 FROM lancamento o WHERE o.id = NEW.estorno_de AND o.estorno_de IS NULL
      AND o.valor_centavos = -NEW.valor_centavos AND o.natureza = NEW.natureza
      AND o.vinculo_id IS NEW.vinculo_id AND o.fornecedor_id IS NEW.fornecedor_id)
BEGIN SELECT RAISE(ABORT, 'estorno inválido: só de um lançamento original, com o valor oposto'); END;
CREATE TRIGGER lancamento_sem_update BEFORE UPDATE ON lancamento
BEGIN SELECT RAISE(ABORT, 'lancamento é só por acréscimo'); END;
CREATE TRIGGER lancamento_sem_delete BEFORE DELETE ON lancamento
BEGIN SELECT RAISE(ABORT, 'lancamento é só por acréscimo'); END;
CREATE TRIGGER lancamento_estorno_solta_extras AFTER INSERT ON lancamento
WHEN NEW.estorno_de IS NOT NULL
BEGIN UPDATE lancamento_ocorrencia SET ativo = 0 WHERE lancamento_id = NEW.estorno_de AND ativo = 1; END;

-- ---------- fechamento ----------
CREATE TABLE fechamento (
    competencia   TEXT PRIMARY KEY CHECK (competencia GLOB '[0-9][0-9][0-9][0-9]-[01][0-9]'),
    -- `rascunho` fica reservado para uma reabertura futura; hoje a linha nasce na aprovação.
    estado        TEXT NOT NULL CHECK (estado IN ('rascunho', 'aprovado', 'enviado')),
    versao        INTEGER NOT NULL CHECK (versao >= 1),
    aprovado_em   TEXT NOT NULL,
    aprovado_por  TEXT NOT NULL REFERENCES usuario (id),
    -- "Digitei no Onvio em dd/mm": a data informada, e quem marcou e quando.
    enviado_data  TEXT CHECK (enviado_data IS NULL OR date(enviado_data) = enviado_data),
    enviado_em    TEXT,
    enviado_por   TEXT REFERENCES usuario (id),
    atualizado_em TEXT NOT NULL,
    CHECK ((estado = 'enviado') = (enviado_data IS NOT NULL)),
    CHECK ((enviado_data IS NULL) = (enviado_em IS NULL) AND (enviado_data IS NULL) = (enviado_por IS NULL))
) STRICT;

-- Snapshot imutável de cada versão: a apuração inteira (linhas, itens, memória, totais).
CREATE TABLE fechamento_versao (
    id          TEXT PRIMARY KEY,
    competencia TEXT NOT NULL REFERENCES fechamento (competencia),
    versao      INTEGER NOT NULL CHECK (versao >= 1),
    -- A v1 é a aprovação; as seguintes são retificações, com motivo.
    motivo      TEXT CHECK (motivo IS NULL OR length(trim(motivo)) BETWEEN 1 AND 500),
    conteudo    TEXT NOT NULL CHECK (json_valid(conteudo)),
    -- SHA-256 (hex) do `conteudo`, que é JSON canônico (chaves em ordem, sem espaços).
    hash        TEXT NOT NULL CHECK (length(hash) = 64),
    criado_em   TEXT NOT NULL,
    criado_por  TEXT NOT NULL REFERENCES usuario (id),
    CHECK ((versao = 1) = (motivo IS NULL)),
    UNIQUE (competencia, versao)
) STRICT;
CREATE TRIGGER fechamento_versao_imutavel BEFORE UPDATE ON fechamento_versao
BEGIN SELECT RAISE(ABORT, 'o snapshot do fechamento é imutável'); END;
CREATE TRIGGER fechamento_versao_sem_delete BEFORE DELETE ON fechamento_versao
BEGIN SELECT RAISE(ABORT, 'o snapshot do fechamento é imutável'); END;

-- "Ciente" da Direção numa pendência do fechamento (não bloqueia a aprovação).
-- `chave` identifica a pendência: vínculo, rubrica, tipo e texto.
CREATE TABLE fechamento_ciente (
    competencia TEXT NOT NULL CHECK (competencia GLOB '[0-9][0-9][0-9][0-9]-[01][0-9]'),
    chave       TEXT NOT NULL CHECK (length(chave) BETWEEN 1 AND 800),
    por         TEXT NOT NULL REFERENCES usuario (id),
    em          TEXT NOT NULL,
    PRIMARY KEY (competencia, chave)
) STRICT;

-- Resolução de deriva, por item (vínculo × rubrica), só por acréscimo.
CREATE TABLE deriva_resolucao (
    id                 TEXT PRIMARY KEY,
    competencia        TEXT NOT NULL REFERENCES fechamento (competencia),
    -- Versão aprovada em que a deriva apareceu.
    versao             INTEGER NOT NULL CHECK (versao >= 1),
    vinculo_id         TEXT NOT NULL REFERENCES vinculo (id),
    rubrica            TEXT NOT NULL CHECK (rubrica IN ('va', 'vt', 'adiantamento')),
    antes_centavos     INTEGER,
    depois_centavos    INTEGER,
    diferenca_centavos INTEGER NOT NULL,
    resolucao          TEXT NOT NULL CHECK (resolucao IN ('retificada', 'levada')),
    -- Levada: a competência que recebe a diferença (M+1).
    destino            TEXT CHECK (destino IS NULL OR destino GLOB '[0-9][0-9][0-9][0-9]-[01][0-9]'),
    -- Retificada: a versão nova.
    versao_nova        INTEGER,
    criado_em          TEXT NOT NULL,
    criado_por         TEXT NOT NULL REFERENCES usuario (id),
    CHECK ((resolucao = 'levada') = (destino IS NOT NULL)),
    CHECK ((resolucao = 'retificada') = (versao_nova IS NOT NULL))
) STRICT;
CREATE INDEX deriva_resolucao_por_competencia ON deriva_resolucao (competencia, versao);
CREATE INDEX deriva_resolucao_por_destino ON deriva_resolucao (destino, vinculo_id) WHERE destino IS NOT NULL;
CREATE TRIGGER deriva_resolucao_sem_update BEFORE UPDATE ON deriva_resolucao
BEGIN SELECT RAISE(ABORT, 'deriva_resolucao é só por acréscimo'); END;
CREATE TRIGGER deriva_resolucao_sem_delete BEFORE DELETE ON deriva_resolucao
BEGIN SELECT RAISE(ABORT, 'deriva_resolucao é só por acréscimo'); END;

-- Pendência de compensação (ADR 0006): valor da versão retificada − valor da versão aprovada
-- anterior (o que foi enviado). Positivo: a pagar à pessoa; negativo: a descontar.
CREATE TABLE pendencia_compensacao (
    id                 TEXT PRIMARY KEY,
    competencia        TEXT NOT NULL REFERENCES fechamento (competencia),
    versao             INTEGER NOT NULL CHECK (versao >= 2),
    vinculo_id         TEXT NOT NULL REFERENCES vinculo (id),
    rubrica            TEXT NOT NULL CHECK (rubrica IN ('va', 'vt', 'adiantamento')),
    anterior_centavos  INTEGER NOT NULL,
    previsto_centavos  INTEGER NOT NULL,
    valor_centavos     INTEGER NOT NULL CHECK (valor_centavos <> 0),
    -- `substituida`: uma retificação seguinte refez a conta do mesmo item.
    estado             TEXT NOT NULL DEFAULT 'aberta'
                           CHECK (estado IN ('aberta', 'lancada', 'dispensada', 'substituida')),
    lancamento_id      TEXT REFERENCES lancamento (id),
    motivo             TEXT CHECK (motivo IS NULL OR length(trim(motivo)) BETWEEN 1 AND 500),
    resolvida_em       TEXT,
    resolvida_por      TEXT REFERENCES usuario (id),
    criado_em          TEXT NOT NULL,
    criado_por         TEXT NOT NULL REFERENCES usuario (id),
    CHECK (valor_centavos = previsto_centavos - anterior_centavos),
    CHECK ((estado = 'lancada') = (lancamento_id IS NOT NULL)),
    CHECK (estado <> 'dispensada' OR motivo IS NOT NULL),
    CHECK ((estado = 'aberta') = (resolvida_em IS NULL) AND (resolvida_em IS NULL) = (resolvida_por IS NULL))
) STRICT;
CREATE INDEX pendencia_compensacao_por_estado ON pendencia_compensacao (estado, competencia);
CREATE INDEX pendencia_compensacao_por_vinculo ON pendencia_compensacao (vinculo_id);
CREATE UNIQUE INDEX pendencia_compensacao_um_lancamento ON pendencia_compensacao (lancamento_id)
    WHERE lancamento_id IS NOT NULL;

-- ---------- apuração: valor manual convertido em ajuste ----------
-- Quando um item com valor digitado passa a ser calculável (ou o contrário), o recálculo mantém o
-- valor final e marca o item. Aprovar fica bloqueado até o "ciente" ou um novo ajuste.
ALTER TABLE apuracao_item ADD COLUMN manual_convertido INTEGER NOT NULL DEFAULT 0
    CHECK (manual_convertido IN (0, 1));
