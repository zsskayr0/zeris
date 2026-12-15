-- 0034 — Quando o servidor foi instalado (Configurações → Sistema).
-- Grava `instalado_em` em `configuracao` uma vez só (INSERT OR IGNORE, nunca sobrescreve), com o
-- registro mais antigo que houver: o menor entre a primeira migração aplicada (`schema_migracao`),
-- o primeiro usuário e a primeira entrada da auditoria. Num banco novo, as migrações 1 a 33 rodam
-- no mesmo arranque, então vale o primeiro arranque; no banco de produção que já existe, vale o
-- registro mais antigo. Se nada existir, não grava (o servidor grava no primeiro arranque).
INSERT OR IGNORE INTO configuracao (chave, valor, atualizado_em)
SELECT 'instalado_em', m, m
FROM (SELECT min(v) AS m
      FROM (SELECT min(aplicada_em) AS v FROM schema_migracao
            UNION ALL SELECT min(criado_em) FROM usuario
            UNION ALL SELECT min(ocorrido_em) FROM auditoria))
WHERE m IS NOT NULL;
