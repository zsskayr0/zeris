-- F3, fatia 1 (D36): o extra interno no holerite passa a ter valor, pela regra
-- `extra_holerite_v1` (salário do cargo ÷ divisor × horas × (1 + adicional)), e o comprovante do
-- livro pode ser enviado na hora.

-- ---------- parâmetros de D36, desde o 1º dia da competência desta fatia ----------
-- Adicional de 60,67% (base 1/10000), divisor 220 e 12 horas, todos confirmados pelo usuário.
INSERT INTO parametro (id, chave, valor, inicio, motivo, criado_em) VALUES
    ('01a25104-d1a1-7021-8021-000000000021', 'extra_holerite_adicional', 6067, '2026-12-01', 'D36', '2026-12-12T18:00:00.000Z'),
    ('01a25104-d1a2-7022-8022-000000000022', 'extra_holerite_divisor', 220, '2026-12-01', 'D36', '2026-12-12T18:00:00.000Z'),
    ('01a25104-d1a3-7023-8023-000000000023', 'extra_holerite_horas', 12, '2026-12-01', 'D36', '2026-12-12T18:00:00.000Z');

-- ---------- cargo: o extra de quem tem este cargo sai no holerite ----------
-- Nenhum cargo vem marcado: a Direção marca pela interface.
ALTER TABLE cargo ADD COLUMN extra_em_holerite INTEGER NOT NULL DEFAULT 0 CHECK (extra_em_holerite IN (0, 1));

-- ---------- memória de cálculo do extra quitado ----------
-- Salário usado, parâmetros e regra, copiados no momento da quitação (JSON).
ALTER TABLE lancamento_ocorrencia ADD COLUMN memoria TEXT CHECK (memoria IS NULL OR json_valid(memoria));
DROP TRIGGER lancamento_ocorrencia_so_desativa;
CREATE TRIGGER lancamento_ocorrencia_so_desativa BEFORE UPDATE ON lancamento_ocorrencia
WHEN NOT (OLD.ativo = 1 AND NEW.ativo = 0 AND NEW.lancamento_id = OLD.lancamento_id
          AND NEW.ocorrencia_id = OLD.ocorrencia_id AND NEW.valor_centavos = OLD.valor_centavos
          AND NEW.memoria IS OLD.memoria)
BEGIN SELECT RAISE(ABORT, 'lancamento_ocorrencia só pode ser desativada'); END;

-- ---------- comprovante de pagamento ----------
-- Categoria própria (classe remuneração). O comprovante de um pagamento a fornecedor não tem
-- pessoa: é o único documento ativo sem pessoa, e só se chega a ele pelo lançamento.
INSERT OR IGNORE INTO documento_categoria (id, nome, classe_sensibilidade, exige_validade, ordem, ativa, criado_em, atualizado_em) VALUES
    ('01a25104-d1a4-7024-8024-000000000024', 'Comprovante de pagamento', 'remuneracao', 0, 80, 1,
     '2026-12-12T18:00:00.000Z', '2026-12-12T18:00:00.000Z');
DROP TRIGGER documento_estado_coerente_ins;
DROP TRIGGER documento_estado_coerente_upd;
CREATE TRIGGER documento_estado_coerente_ins BEFORE INSERT ON documento
WHEN (NEW.estado = 'descartado') <> (NEW.descarte_tipo IS NOT NULL)
  OR (NEW.estado = 'ativo' AND ((NEW.pessoa_id IS NULL AND NEW.categoria_id <> '01a25104-d1a4-7024-8024-000000000024')
                                OR NEW.categoria_id = '01a25104-d18f-700f-800f-00000000000f'))
BEGIN SELECT RAISE(ABORT, 'estado de documento incoerente'); END;
CREATE TRIGGER documento_estado_coerente_upd BEFORE UPDATE OF estado, pessoa_id, categoria_id, descarte_tipo ON documento
WHEN (NEW.estado = 'descartado') <> (NEW.descarte_tipo IS NOT NULL)
  OR (NEW.estado = 'ativo' AND ((NEW.pessoa_id IS NULL AND NEW.categoria_id <> '01a25104-d1a4-7024-8024-000000000024')
                                OR NEW.categoria_id = '01a25104-d18f-700f-800f-00000000000f'))
BEGIN SELECT RAISE(ABORT, 'estado de documento incoerente'); END;
