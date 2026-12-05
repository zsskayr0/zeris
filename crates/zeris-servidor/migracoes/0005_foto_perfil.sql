-- 0005 — Foto de perfil. A imagem (recodificada pelo servidor, sem metadados) fica no armazém
-- de blobs (ADR 0003); o usuário guarda só o hash da foto atual. NULL = iniciais.
-- Só para frente: depois de aplicada em qualquer banco, esta migração não é mais editada.
--
-- Trocar ou remover a foto não apaga o blob anterior: blobs são imutáveis.
ALTER TABLE usuario ADD COLUMN foto_sha256 TEXT REFERENCES blob (sha256);
