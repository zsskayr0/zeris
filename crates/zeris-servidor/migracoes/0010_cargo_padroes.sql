-- F1, fatia 4a: padrões do cargo, herdados pelo vínculo na criação (que pode sobrescrever).
-- Nada é calculado a partir deles (adiantamento, extras etc. são da F3).
ALTER TABLE cargo ADD COLUMN codigo TEXT CHECK (codigo IS NULL OR length(trim(codigo)) BETWEEN 1 AND 10);
ALTER TABLE cargo ADD COLUMN ordem INTEGER CHECK (ordem IS NULL OR ordem BETWEEN 0 AND 9999);
ALTER TABLE cargo ADD COLUMN vinculo_padrao TEXT
    CHECK (vinculo_padrao IS NULL OR vinculo_padrao IN ('clt', 'informal', 'contrato', 'externo_extra'));
ALTER TABLE cargo ADD COLUMN regime TEXT
    CHECK (regime IS NULL OR regime IN ('expediente_5x2', 'jornada_programada', 'plantao_12x36'));
ALTER TABLE cargo ADD COLUMN dias_trabalho TEXT CHECK (dias_trabalho IS NULL OR length(dias_trabalho) <= 120);
ALTER TABLE cargo ADD COLUMN hora_inicio TEXT CHECK (hora_inicio IS NULL OR hora_inicio GLOB '[0-2][0-9]:[0-5][0-9]');
ALTER TABLE cargo ADD COLUMN hora_fim TEXT CHECK (hora_fim IS NULL OR hora_fim GLOB '[0-2][0-9]:[0-5][0-9]');
-- Carga horária em minutos por semana ou por mês.
ALTER TABLE cargo ADD COLUMN carga_minutos INTEGER CHECK (carga_minutos IS NULL OR carga_minutos BETWEEN 1 AND 44640);
ALTER TABLE cargo ADD COLUMN carga_unidade TEXT CHECK (carga_unidade IS NULL OR carga_unidade IN ('semanal', 'mensal'));
ALTER TABLE cargo ADD COLUMN observacao TEXT CHECK (observacao IS NULL OR length(observacao) <= 500);
CREATE UNIQUE INDEX cargo_por_codigo ON cargo (codigo COLLATE NOCASE) WHERE codigo IS NOT NULL;
