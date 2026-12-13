-- F3, fatia 1: livro de pagamentos (ADR 0006), benefícios por vínculo com vigência e os
-- parâmetros de VA, VT, adiantamento e marmita (ADR 0007).

-- ---------- parâmetros ----------
-- As chaves novas (`va_dia`, `vt_dia`, `adiantamento_percentual`, `marmita_valor`) são do enum
-- do código. Sem valor inicial, a não ser a marmita (D30: R$ 20,00), desde o 1º dia da
-- competência em que esta fatia foi escrita (12/2026).
INSERT INTO parametro (id, chave, valor, inicio, motivo, criado_em) VALUES
    ('01a25104-d1a0-7020-8020-000000000020', 'marmita_valor', 2000, '2026-12-01', 'D30', '2026-12-12T15:00:00.000Z');

-- ---------- o que o vínculo recebe, com vigência [inicio, fim) ----------
CREATE TABLE vinculo_elegibilidade (
    id               TEXT PRIMARY KEY,
    vinculo_id       TEXT NOT NULL REFERENCES vinculo (id),
    inicio           TEXT NOT NULL CHECK (date(inicio) = inicio),
    fim              TEXT CHECK (fim IS NULL OR (date(fim) = fim AND fim > inicio)),
    va               INTEGER NOT NULL CHECK (va IN (0, 1)),
    vt               INTEGER NOT NULL CHECK (vt IN (0, 1)),
    -- Passagens por dia; só com VT.
    vt_passagens_dia INTEGER CHECK (vt_passagens_dia IS NULL OR vt_passagens_dia BETWEEN 1 AND 20),
    adiantamento     INTEGER NOT NULL CHECK (adiantamento IN (0, 1)),
    CHECK ((vt = 1) = (vt_passagens_dia IS NOT NULL))
) STRICT;
CREATE INDEX vinculo_elegibilidade_por_vinculo ON vinculo_elegibilidade (vinculo_id, inicio);
CREATE TRIGGER vinculo_elegibilidade_sem_sobreposicao_ins BEFORE INSERT ON vinculo_elegibilidade
WHEN EXISTS (SELECT 1 FROM vinculo_elegibilidade o WHERE o.vinculo_id = NEW.vinculo_id
    AND o.inicio < coalesce(NEW.fim, '9999-12-31') AND NEW.inicio < coalesce(o.fim, '9999-12-31'))
BEGIN SELECT RAISE(ABORT, 'vigência sobreposta em vinculo_elegibilidade'); END;
CREATE TRIGGER vinculo_elegibilidade_sem_sobreposicao_upd BEFORE UPDATE OF vinculo_id, inicio, fim ON vinculo_elegibilidade
WHEN EXISTS (SELECT 1 FROM vinculo_elegibilidade o WHERE o.vinculo_id = NEW.vinculo_id AND o.id <> NEW.id
    AND o.inicio < coalesce(NEW.fim, '9999-12-31') AND NEW.inicio < coalesce(o.fim, '9999-12-31'))
BEGIN SELECT RAISE(ABORT, 'vigência sobreposta em vinculo_elegibilidade'); END;

-- ---------- livro de pagamentos: só por acréscimo ----------
-- Valor com sinal: crédito à pessoa positivo; desconto negativo. O estorno é um lançamento
-- novo, com o valor oposto, que aponta para o original; os dois continuam visíveis.
CREATE TABLE lancamento (
    id             TEXT PRIMARY KEY,
    vinculo_id     TEXT REFERENCES vinculo (id),
    fornecedor_id  TEXT REFERENCES fornecedor (id),
    natureza       TEXT NOT NULL CHECK (natureza IN (
                       'credito_va', 'credito_vt', 'adiantamento', 'valor_depositado', 'vale_antecipado',
                       'diferenca_deposito', 'desconto_marmita', 'extra_holerite', 'extra_por_fora',
                       'pagamento_contratado')),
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
    CHECK ((vinculo_id IS NULL) <> (fornecedor_id IS NULL))
) STRICT;
CREATE INDEX lancamento_por_vinculo ON lancamento (vinculo_id, competencia);
CREATE INDEX lancamento_por_fornecedor ON lancamento (fornecedor_id, competencia);
-- Um original tem no máximo um estorno.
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

-- Quitação de extras: um extra só pode estar ligado a um lançamento ativo (não estornado).
CREATE TABLE lancamento_ocorrencia (
    lancamento_id  TEXT NOT NULL REFERENCES lancamento (id),
    ocorrencia_id  TEXT NOT NULL REFERENCES ocorrencia (id),
    -- Valor deste extra dentro do lançamento, copiado no momento da quitação.
    valor_centavos INTEGER NOT NULL CHECK (valor_centavos > 0),
    ativo          INTEGER NOT NULL DEFAULT 1 CHECK (ativo IN (0, 1)),
    PRIMARY KEY (lancamento_id, ocorrencia_id)
) STRICT;
CREATE UNIQUE INDEX lancamento_ocorrencia_um_ativo ON lancamento_ocorrencia (ocorrencia_id) WHERE ativo = 1;
CREATE TRIGGER lancamento_ocorrencia_so_desativa BEFORE UPDATE ON lancamento_ocorrencia
WHEN NOT (OLD.ativo = 1 AND NEW.ativo = 0 AND NEW.lancamento_id = OLD.lancamento_id
          AND NEW.ocorrencia_id = OLD.ocorrencia_id AND NEW.valor_centavos = OLD.valor_centavos)
BEGIN SELECT RAISE(ABORT, 'lancamento_ocorrencia só pode ser desativada'); END;
CREATE TRIGGER lancamento_ocorrencia_sem_delete BEFORE DELETE ON lancamento_ocorrencia
BEGIN SELECT RAISE(ABORT, 'lancamento_ocorrencia é só por acréscimo'); END;
-- O estorno solta os extras do original, na mesma transação.
CREATE TRIGGER lancamento_estorno_solta_extras AFTER INSERT ON lancamento
WHEN NEW.estorno_de IS NOT NULL
BEGIN UPDATE lancamento_ocorrencia SET ativo = 0 WHERE lancamento_id = NEW.estorno_de AND ativo = 1; END;
