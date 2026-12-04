-- 0002 — Contas e acesso: configuração da instalação e links de uso único (convite e redefinição).
-- Só para frente: depois de aplicada em qualquer banco, esta migração não é mais editada.
--
-- A auditoria NÃO é recriada: os eventos novos usam as ações existentes (`criacao`, `mudanca`)
-- com `entidade` = 'convite' / 'configuracao' e o nome do evento em `depois.evento`
-- (`convite_criado`, `convite_revogado`, `convite_usado`, `instalacao`).

-- Chave/valor da instalação. O nome da instituição fica aqui, nunca no código (o repositório é público).
CREATE TABLE configuracao (
    chave         TEXT PRIMARY KEY,
    valor         TEXT NOT NULL,
    atualizado_em TEXT NOT NULL
) STRICT;

-- Link de uso único. O token nunca é guardado: só o SHA-256 dele, como nas sessões.
CREATE TABLE convite (
    id          TEXT PRIMARY KEY,
    token_hash  TEXT NOT NULL UNIQUE,
    tipo        TEXT NOT NULL CHECK (tipo IN ('cadastro', 'redefinicao')),
    -- Na redefinição: de quem é a senha. No cadastro: nulo (o usuário ainda não existe).
    usuario_id  TEXT REFERENCES usuario (id),
    -- Só no cadastro: nome e papel escolhidos pela Direção.
    nome        TEXT,
    papel       TEXT CHECK (papel IS NULL OR papel IN ('direcao', 'administrativo', 'consulta')),
    -- Nulo = gerado pelo terminal de emergência (`zeris gerar-redefinicao`).
    criado_por  TEXT REFERENCES usuario (id),
    criado_em   TEXT NOT NULL,
    expira_em   TEXT NOT NULL,
    usado_em    TEXT,
    revogado_em TEXT,
    -- O usuário criado (cadastro) ou que redefiniu a senha (redefinição).
    usado_por   TEXT REFERENCES usuario (id),
    CHECK (
        (tipo = 'cadastro' AND usuario_id IS NULL AND nome IS NOT NULL AND papel IS NOT NULL)
        OR (tipo = 'redefinicao' AND usuario_id IS NOT NULL AND nome IS NULL AND papel IS NULL)
    ),
    CHECK ((usado_em IS NULL) = (usado_por IS NULL)),
    CHECK (usado_em IS NULL OR revogado_em IS NULL)
) STRICT;
CREATE INDEX convite_por_usuario ON convite (usuario_id);

-- No máximo um link de redefinição em aberto por usuário (gerar um novo revoga o anterior).
CREATE UNIQUE INDEX convite_redefinicao_aberta ON convite (usuario_id)
    WHERE tipo = 'redefinicao' AND usado_em IS NULL AND revogado_em IS NULL;
