-- F3, fatia 4 (D40): pacote de envio ao Onvio ("Lançamento de Rubricas", mensal).

-- ---------- adicional do extra no holerite: 60% (rubrica 160) ----------
-- A linha de D36 (60,67%) começa em 01/12/2026, o mesmo dia da correção: não cabe uma vigência
-- nova, então é uma correção no lugar. Extras já quitados guardam a memória com o valor antigo.
UPDATE parametro SET valor = 6000, motivo = 'D40'
 WHERE id = '01a25104-d1a1-7021-8021-000000000021' AND valor = 6067;

-- ---------- hora noturna reduzida: não (D40) ----------
INSERT INTO parametro (id, chave, valor, inicio, motivo, criado_em) VALUES
    ('01a25104-d1a5-7025-8025-000000000025', 'noturno_hora_reduzida', 0, '2026-12-01', 'D40', '2026-12-14T18:00:00.000Z');

-- ---------- o pacote congelado em cada versão do fechamento ----------
CREATE TABLE fechamento_onvio (
    competencia TEXT NOT NULL,
    versao      INTEGER NOT NULL CHECK (versao >= 1),
    conteudo    TEXT NOT NULL CHECK (json_valid(conteudo)),
    criado_em   TEXT NOT NULL,
    PRIMARY KEY (competencia, versao)
) STRICT;
CREATE TRIGGER fechamento_onvio_sem_update BEFORE UPDATE ON fechamento_onvio
BEGIN SELECT RAISE(ABORT, 'o pacote de uma versão é imutável'); END;
CREATE TRIGGER fechamento_onvio_sem_delete BEFORE DELETE ON fechamento_onvio
BEGIN SELECT RAISE(ABORT, 'o pacote de uma versão é imutável'); END;

-- ---------- linha digitada no Onvio (não muda o fechamento) ----------
CREATE TABLE onvio_lancado (
    competencia TEXT NOT NULL,
    vinculo_id  TEXT NOT NULL REFERENCES vinculo (id),
    -- Células no momento da marca (JSON): se mudarem, a tela avisa.
    conteudo    TEXT NOT NULL,
    lancado_em  TEXT NOT NULL,
    lancado_por TEXT NOT NULL REFERENCES usuario (id),
    PRIMARY KEY (competencia, vinculo_id)
) STRICT;
