-- F2, fatia 2: troca de plantão (efeito `troca`, arquitetura §6).
-- Cada perna é uma ocorrência no vínculo de quem cede o plantão do dia; aqui fica quem assume.
-- A equipe e o horário não são guardados: saem da escala de quem cede, no dia.

-- Tipo inicial [RECOMENDAÇÃO, editável pela Direção]. Se já existir um tipo com o mesmo nome, fica ele.
INSERT OR IGNORE INTO ocorrencia_tipo (id, nome, atalho, efeito, classe_sensibilidade, criado_em, atualizado_em) VALUES
    ('01a25104-d19f-701f-801f-00000000001f', 'Troca de plantão', NULL, 'troca', 'geral',
     '2026-12-12T15:00:00.000Z', '2026-12-12T15:00:00.000Z');

CREATE TABLE ocorrencia_troca (
    ocorrencia_id         TEXT PRIMARY KEY REFERENCES ocorrencia (id),
    -- Quem assume o plantão cedido.
    substituto_vinculo_id TEXT NOT NULL REFERENCES vinculo (id),
    -- A outra perna da mesma troca (B cede o dia Y para A), se houver.
    par_ocorrencia_id     TEXT REFERENCES ocorrencia (id)
) STRICT;
CREATE INDEX ocorrencia_troca_por_substituto ON ocorrencia_troca (substituto_vinculo_id);
