-- 0033 — Feriado com tipo (feriado | facultativo), lugar (UF e município) e fonte (D50).
-- Só `tipo = 'feriado'` tem efeito (expediente 5x2 não trabalha; plantão tem feriado trabalhado).
-- `facultativo` é só registro, mostrado com selo. Os registros atuais ficam como 'feriado'.
-- `abrangencia` continua (nacional | estadual | municipal). `fonte`: lei ou ato que cita a origem.
ALTER TABLE feriado ADD COLUMN tipo TEXT NOT NULL DEFAULT 'feriado' CHECK (tipo IN ('feriado', 'facultativo'));
ALTER TABLE feriado ADD COLUMN uf TEXT CHECK (uf IS NULL OR length(uf) = 2);
ALTER TABLE feriado ADD COLUMN municipio_ibge TEXT CHECK (municipio_ibge IS NULL OR length(municipio_ibge) = 7);
ALTER TABLE feriado ADD COLUMN fonte TEXT CHECK (fonte IS NULL OR length(fonte) BETWEEN 1 AND 300);
