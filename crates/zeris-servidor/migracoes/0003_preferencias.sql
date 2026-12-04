-- 0003 — Preferências de interface por perfil (D26), sincronizadas entre aparelhos.
-- Só para frente: depois de aplicada em qualquer banco, esta migração não é mais editada.
--
-- Preferência visual não é dado de RH: não passa pela auditoria. Vale a última escrita;
-- `versao` é incrementada a cada gravação.
CREATE TABLE preferencia_usuario (
    usuario_id    TEXT PRIMARY KEY REFERENCES usuario (id),
    dados         TEXT NOT NULL CHECK (json_valid(dados) AND json_type(dados) = 'object'),
    versao        INTEGER NOT NULL CHECK (versao >= 1),
    atualizado_em TEXT NOT NULL
) STRICT;
