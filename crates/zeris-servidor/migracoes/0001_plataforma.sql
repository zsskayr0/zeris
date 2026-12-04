-- 0001 — Plataforma: usuários, sessões, auditoria, acesso sensível, idempotência, blobs e backup.
-- Só para frente: depois de aplicada em qualquer banco, esta migração não é mais editada.

CREATE TABLE usuario (
    id            TEXT PRIMARY KEY,
    login         TEXT NOT NULL UNIQUE COLLATE NOCASE,
    nome          TEXT NOT NULL,
    senha_hash    TEXT NOT NULL,
    papel         TEXT NOT NULL CHECK (papel IN ('direcao', 'administrativo', 'consulta')),
    ativo         INTEGER NOT NULL DEFAULT 1 CHECK (ativo IN (0, 1)),
    trocar_senha  INTEGER NOT NULL DEFAULT 1 CHECK (trocar_senha IN (0, 1)),
    criado_em     TEXT NOT NULL,
    atualizado_em TEXT NOT NULL
) STRICT;

-- O token nunca é guardado: só o SHA-256 dele.
CREATE TABLE sessao (
    id            TEXT PRIMARY KEY,
    token_hash    TEXT NOT NULL UNIQUE,
    usuario_id    TEXT NOT NULL REFERENCES usuario (id),
    dispositivo   TEXT NOT NULL,
    criada_em     TEXT NOT NULL,
    ultimo_uso_em TEXT NOT NULL,
    expira_em     TEXT NOT NULL,
    revogada_em   TEXT
) STRICT;
CREATE INDEX sessao_por_usuario ON sessao (usuario_id);

-- Append-only. `seq` é monotônico e serve de cursor de mudanças.
CREATE TABLE auditoria (
    seq         INTEGER PRIMARY KEY AUTOINCREMENT,
    ocorrido_em TEXT NOT NULL,
    usuario_id  TEXT REFERENCES usuario (id),
    acao        TEXT NOT NULL CHECK (acao IN (
                    'criacao', 'mudanca', 'correcao', 'exclusao_logica', 'restauracao',
                    'mesclagem', 'aprovacao', 'reabertura', 'envio',
                    'login', 'login_recusado', 'logout', 'sessao_revogada', 'senha_redefinida')),
    entidade    TEXT NOT NULL,
    entidade_id TEXT NOT NULL,
    antes       TEXT CHECK (antes IS NULL OR json_valid(antes)),
    depois      TEXT CHECK (depois IS NULL OR json_valid(depois)),
    motivo      TEXT,
    origem      TEXT NOT NULL,
    lote_id     TEXT,
    request_id  TEXT
) STRICT;
CREATE INDEX auditoria_por_entidade ON auditoria (entidade, entidade_id);

CREATE TRIGGER auditoria_sem_update BEFORE UPDATE ON auditoria
BEGIN
    SELECT RAISE(ABORT, 'auditoria é append-only');
END;
CREATE TRIGGER auditoria_sem_delete BEFORE DELETE ON auditoria
BEGIN
    SELECT RAISE(ABORT, 'auditoria é append-only');
END;

-- Quem viu dado sensível, quando e o quê (ADR 0013). Também append-only.
CREATE TABLE acesso_sensivel (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    ocorrido_em TEXT NOT NULL,
    usuario_id  TEXT NOT NULL REFERENCES usuario (id),
    classe      TEXT NOT NULL CHECK (classe IN (
                    'pessoal', 'saude', 'beneficios', 'remuneracao', 'bancario', 'disciplinar')),
    tipo        TEXT NOT NULL CHECK (tipo IN ('documento', 'campo', 'zip', 'pacote', 'exportacao')),
    alvo        TEXT NOT NULL CHECK (json_valid(alvo)),
    request_id  TEXT
) STRICT;
CREATE INDEX acesso_sensivel_por_usuario ON acesso_sensivel (usuario_id, ocorrido_em);

CREATE TRIGGER acesso_sensivel_sem_update BEFORE UPDATE ON acesso_sensivel
BEGIN
    SELECT RAISE(ABORT, 'acesso_sensivel é append-only');
END;
CREATE TRIGGER acesso_sensivel_sem_delete BEFORE DELETE ON acesso_sensivel
BEGIN
    SELECT RAISE(ABORT, 'acesso_sensivel é append-only');
END;

-- Repetir uma criação com a mesma chave devolve o mesmo resultado.
CREATE TABLE idempotencia (
    usuario_id  TEXT NOT NULL REFERENCES usuario (id),
    chave       TEXT NOT NULL,
    rota        TEXT NOT NULL,
    status      INTEGER NOT NULL,
    resposta    TEXT NOT NULL CHECK (json_valid(resposta)),
    criada_em   TEXT NOT NULL,
    expira_em   TEXT NOT NULL,
    PRIMARY KEY (usuario_id, chave)
) STRICT;

-- Conteúdo imutável endereçado por SHA-256 (ADR 0003). O arquivo fica em blobs/sha256/ab/cd/<hash>.
CREATE TABLE blob (
    sha256        TEXT PRIMARY KEY CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    tamanho       INTEGER NOT NULL CHECK (tamanho > 0),
    mime          TEXT NOT NULL,
    criado_em     TEXT NOT NULL,
    verificado_em TEXT
) STRICT;

-- Último ciclo de backup por destino: sustenta o selo "protegido às HH:MM".
CREATE TABLE backup_estado (
    destino           TEXT PRIMARY KEY,
    ultimo_sucesso_em TEXT,
    ultima_falha_em   TEXT,
    ultima_mensagem   TEXT
) STRICT;
