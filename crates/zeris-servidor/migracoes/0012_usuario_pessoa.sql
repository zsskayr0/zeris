-- F2: usuário vinculado a uma pessoa (opcional), definido pela Direção.
-- Uma pessoa tem no máximo um usuário. Desligar a pessoa não desativa o usuário.
ALTER TABLE usuario ADD COLUMN pessoa_id TEXT REFERENCES pessoa (id);

CREATE UNIQUE INDEX usuario_por_pessoa ON usuario (pessoa_id) WHERE pessoa_id IS NOT NULL;
