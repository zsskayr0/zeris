-- F2, fatia 3 (D35): o departamento vira o eixo principal do quadro.
-- Departamento ganha responsável (opcional, auditado) e ordem; cargo ganha departamento padrão,
-- herdado pelo vínculo criado sem departamento.
ALTER TABLE departamento ADD COLUMN responsavel_pessoa_id TEXT REFERENCES pessoa (id);
ALTER TABLE departamento ADD COLUMN ordem INTEGER CHECK (ordem IS NULL OR ordem BETWEEN 0 AND 9999);
ALTER TABLE cargo ADD COLUMN departamento_padrao_id TEXT REFERENCES departamento (id);
