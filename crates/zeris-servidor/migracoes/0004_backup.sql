-- 0004 — Motor de backup (ADR 0012): histórico de execuções e destino externo ou local.
-- Só para frente: depois de aplicada em qualquer banco, esta migração não é mais editada.

-- Só destino externo (fora da VPS) conta para o selo "protegido às HH:MM". Um repositório
-- restic num caminho local serve para teste e não protege contra a perda do host.
ALTER TABLE backup_estado ADD COLUMN externo INTEGER NOT NULL DEFAULT 0 CHECK (externo IN (0, 1));

-- Cada execução do motor, por destino. Alimenta `backup_estado` e, no futuro, a tela de estado.
CREATE TABLE backup_execucao (
    id              TEXT PRIMARY KEY,
    tipo            TEXT NOT NULL CHECK (tipo IN ('backup', 'verificacao')),
    destino         TEXT NOT NULL,
    externo         INTEGER NOT NULL CHECK (externo IN (0, 1)),
    iniciado_em     TEXT NOT NULL,
    concluido_em    TEXT NOT NULL,
    sucesso         INTEGER NOT NULL CHECK (sucesso IN (0, 1)),
    -- Backup: momento do snapshot do banco (o que fica protegido) e o arquivo gerado.
    protegido_ate   TEXT,
    snapshot_banco  TEXT,
    -- Id do snapshot no restic, quando houve sucesso.
    restic_snapshot TEXT,
    mensagem        TEXT
) STRICT;
CREATE INDEX backup_execucao_por_destino ON backup_execucao (destino, iniciado_em);
