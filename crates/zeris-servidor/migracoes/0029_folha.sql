-- D44: nenhum nome de sistema externo. O pacote passa a ser a "folha do mês", e as colunas
-- (rótulo, código de rubrica e ordem) viram configuração editável.

ALTER TABLE fechamento_onvio RENAME TO fechamento_folha;
ALTER TABLE onvio_lancado RENAME TO folha_lancado;
ALTER TABLE onvio_complemento_lancado RENAME TO folha_complemento_lancado;

DROP TRIGGER fechamento_onvio_sem_update;
DROP TRIGGER fechamento_onvio_sem_delete;
CREATE TRIGGER fechamento_folha_sem_update BEFORE UPDATE ON fechamento_folha
BEGIN SELECT RAISE(ABORT, 'a folha de uma versão é imutável'); END;
CREATE TRIGGER fechamento_folha_sem_delete BEFORE DELETE ON fechamento_folha
BEGIN SELECT RAISE(ABORT, 'a folha de uma versão é imutável'); END;

-- ---------- rubricas da folha: cada mudança é uma versão nova; vale a maior ----------
CREATE TABLE folha_rubricas (
    versao     INTEGER PRIMARY KEY CHECK (versao >= 1),
    -- Colunas na ordem da tela: medida, rótulo e código (opcional).
    colunas    TEXT NOT NULL CHECK (json_valid(colunas)),
    criado_em  TEXT NOT NULL,
    criado_por TEXT REFERENCES usuario (id)
) STRICT;
CREATE TRIGGER folha_rubricas_sem_update BEFORE UPDATE ON folha_rubricas
BEGIN SELECT RAISE(ABORT, 'folha_rubricas é só por acréscimo'); END;
CREATE TRIGGER folha_rubricas_sem_delete BEFORE DELETE ON folha_rubricas
BEGIN SELECT RAISE(ABORT, 'folha_rubricas é só por acréscimo'); END;

INSERT INTO folha_rubricas (versao, colunas, criado_em) VALUES (1, json_array(
    json_object('medida', 'adicional_noturno', 'rotulo', 'Adicional noturno', 'codigo', '25'),
    json_object('medida', 'he_feriado', 'rotulo', 'Horas extras em feriado', 'codigo', '200'),
    json_object('medida', 'dias_faltas', 'rotulo', 'Dias de falta', 'codigo', '8792'),
    json_object('medida', 'horas_falta_parcial', 'rotulo', 'Horas de falta parcial', 'codigo', '8069'),
    json_object('medida', 'he_comum', 'rotulo', 'Horas extras comuns', 'codigo', '160'),
    json_object('medida', 'feriado_trabalhado', 'rotulo', 'Feriado trabalhado', 'codigo', '326')
), '2026-12-15T12:00:00.000Z');
