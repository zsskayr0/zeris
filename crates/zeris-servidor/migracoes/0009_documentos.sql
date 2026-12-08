-- F1, fatia 3: documentos ("A classificar", páginas, duplicatas, descarte, sugestões).
-- Só para frente: nada das migrações anteriores é alterado. Sem reconstruir `documento`
-- (referenciada por versões e ligações): só ADD COLUMN, tabelas novas e triggers.

-- ---------- categorias e tipo de ocorrência novos ----------
-- "A definir": categoria técnica do documento ainda "a classificar". Inativa, para não
-- aparecer na escolha; um trigger impede documento ativo nela. Classe `saude` [HIPÓTESE]: o
-- conteúdo é desconhecido e abrir grava o acesso.
-- Atestado e Declaração vêm da lista recomendada da arquitetura §9 [RECOMENDAÇÃO, editáveis];
-- a classe da Declaração é HIPÓTESE.
INSERT INTO documento_categoria (id, nome, classe_sensibilidade, exige_validade, ordem, ativa, criado_em, atualizado_em) VALUES
    ('01a25104-d18f-700f-800f-00000000000f', 'A definir', 'saude', 0, 1000, 0, '2026-12-08T15:00:00.000Z', '2026-12-08T15:00:00.000Z'),
    ('01a25104-d190-7010-8010-000000000010', 'Atestado', 'saude', 0, 32, 1, '2026-12-08T15:00:00.000Z', '2026-12-08T15:00:00.000Z'),
    ('01a25104-d191-7011-8011-000000000011', 'Declaração', 'saude', 0, 34, 1, '2026-12-08T15:00:00.000Z', '2026-12-08T15:00:00.000Z');

-- Tipo "Atestado" (classe `saude`). O efeito `atestado` é só o rótulo do enum fechado: nesta
-- fatia nada é calculado com ele. [PENDENTE F3, D30: efeito em VA, VT e folha.]
INSERT INTO ocorrencia_tipo (id, nome, efeito, classe_sensibilidade, criado_em, atualizado_em) VALUES
    ('01a25104-d192-7012-8012-000000000012', 'Atestado', 'atestado', 'saude', '2026-12-08T15:00:00.000Z', '2026-12-08T15:00:00.000Z');

-- ---------- documento: sugestão de data, descarte e duplicata ----------
-- Data sugerida mandada pelo navegador (EXIF da foto ou data do arquivo): o servidor não lê EXIF.
ALTER TABLE documento ADD COLUMN data_sugerida TEXT
    CHECK (data_sugerida IS NULL OR date(data_sugerida) = data_sugerida);
ALTER TABLE documento ADD COLUMN data_sugerida_origem TEXT
    CHECK (data_sugerida_origem IS NULL OR data_sugerida_origem IN ('exif', 'arquivo'));
-- Estado `descartado` com o tipo: "fora de escopo" (residente ou administrativo), descarte pela
-- Direção com motivo, ou duplicata. Nenhum blob é apagado (D28, ADR 0003).
ALTER TABLE documento ADD COLUMN descarte_tipo TEXT
    CHECK (descarte_tipo IS NULL OR descarte_tipo IN ('fora_de_escopo', 'descarte', 'duplicata'));
ALTER TABLE documento ADD COLUMN descarte_motivo TEXT;
ALTER TABLE documento ADD COLUMN descartado_em TEXT;
ALTER TABLE documento ADD COLUMN descartado_por TEXT REFERENCES usuario (id);
-- "Manter mesmo assim": o aviso de duplicata deixa de aparecer para este documento.
ALTER TABLE documento ADD COLUMN duplicata_mantida INTEGER NOT NULL DEFAULT 0 CHECK (duplicata_mantida IN (0, 1));

CREATE INDEX documento_por_estado ON documento (estado, criado_em, id);

-- Coerência do estado, conferida na escrita:
-- - descartado ⇔ tem tipo de descarte;
-- - ativo exige pessoa e uma categoria que não seja a técnica "A definir".
CREATE TRIGGER documento_estado_coerente_ins BEFORE INSERT ON documento
WHEN (NEW.estado = 'descartado') <> (NEW.descarte_tipo IS NOT NULL)
  OR (NEW.estado = 'ativo' AND (NEW.pessoa_id IS NULL OR NEW.categoria_id = '01a25104-d18f-700f-800f-00000000000f'))
BEGIN SELECT RAISE(ABORT, 'estado de documento incoerente'); END;
CREATE TRIGGER documento_estado_coerente_upd BEFORE UPDATE OF estado, pessoa_id, categoria_id, descarte_tipo ON documento
WHEN (NEW.estado = 'descartado') <> (NEW.descarte_tipo IS NOT NULL)
  OR (NEW.estado = 'ativo' AND (NEW.pessoa_id IS NULL OR NEW.categoria_id = '01a25104-d18f-700f-800f-00000000000f'))
BEGIN SELECT RAISE(ABORT, 'estado de documento incoerente'); END;

-- ---------- páginas (arquitetura §9) ----------
-- Várias fotos = um documento com N páginas. As fotos originais ficam aqui; o arquivo da versão
-- é o PDF derivado delas (`derivado = 1`, regenerável a partir das páginas) ou, sem
-- decodificador (HEIC), a primeira página (`derivado = 0`).
ALTER TABLE documento_versao ADD COLUMN derivado INTEGER NOT NULL DEFAULT 0 CHECK (derivado IN (0, 1));
CREATE INDEX documento_versao_por_blob ON documento_versao (blob_sha256);

CREATE TABLE documento_pagina (
    id            TEXT PRIMARY KEY,
    versao_id     TEXT NOT NULL REFERENCES documento_versao (id),
    n             INTEGER NOT NULL CHECK (n >= 1),
    blob_sha256   TEXT NOT NULL REFERENCES blob (sha256),
    nome_original TEXT,
    UNIQUE (versao_id, n)
) STRICT;
CREATE INDEX documento_pagina_por_blob ON documento_pagina (blob_sha256);

-- ---------- palavras que sugerem a categoria (editáveis, não fixas no código) ----------
-- Comparadas sem acento e sem caixa com as palavras do nome do arquivo e da pasta.
CREATE TABLE documento_palavra_chave (
    id            TEXT PRIMARY KEY,
    palavra       TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(trim(palavra)) BETWEEN 2 AND 40),
    categoria_id  TEXT NOT NULL REFERENCES documento_categoria (id),
    criado_em     TEXT NOT NULL,
    atualizado_em TEXT NOT NULL
) STRICT;
-- Iniciais [RECOMENDAÇÃO, editáveis]; o par "ctps → Admissionais" é HIPÓTESE.
INSERT INTO documento_palavra_chave (id, palavra, categoria_id, criado_em, atualizado_em) VALUES
    ('01a25104-d1a0-7020-8020-000000000020', 'atestado', '01a25104-d190-7010-8010-000000000010', '2026-12-08T15:00:00.000Z', '2026-12-08T15:00:00.000Z'),
    ('01a25104-d1a1-7021-8021-000000000021', 'declaracao', '01a25104-d191-7011-8011-000000000011', '2026-12-08T15:00:00.000Z', '2026-12-08T15:00:00.000Z'),
    ('01a25104-d1a2-7022-8022-000000000022', 'aso', '01a25104-d189-7009-8009-000000000009', '2026-12-08T15:00:00.000Z', '2026-12-08T15:00:00.000Z'),
    ('01a25104-d1a3-7023-8023-000000000023', 'ctps', '01a25104-d188-7008-8008-000000000008', '2026-12-08T15:00:00.000Z', '2026-12-08T15:00:00.000Z'),
    ('01a25104-d1a4-7024-8024-000000000024', 'admissao', '01a25104-d188-7008-8008-000000000008', '2026-12-08T15:00:00.000Z', '2026-12-08T15:00:00.000Z'),
    ('01a25104-d1a5-7025-8025-000000000025', 'rg', '01a25104-d187-7007-8007-000000000007', '2026-12-08T15:00:00.000Z', '2026-12-08T15:00:00.000Z'),
    ('01a25104-d1a6-7026-8026-000000000026', 'cpf', '01a25104-d187-7007-8007-000000000007', '2026-12-08T15:00:00.000Z', '2026-12-08T15:00:00.000Z'),
    ('01a25104-d1a7-7027-8027-000000000027', 'cnh', '01a25104-d187-7007-8007-000000000007', '2026-12-08T15:00:00.000Z', '2026-12-08T15:00:00.000Z'),
    ('01a25104-d1a8-7028-8028-000000000028', 'identidade', '01a25104-d187-7007-8007-000000000007', '2026-12-08T15:00:00.000Z', '2026-12-08T15:00:00.000Z'),
    ('01a25104-d1a9-7029-8029-000000000029', 'contrato', '01a25104-d18a-700a-800a-00000000000a', '2026-12-08T15:00:00.000Z', '2026-12-08T15:00:00.000Z'),
    ('01a25104-d1aa-702a-802a-00000000002a', 'aditivo', '01a25104-d18a-700a-800a-00000000000a', '2026-12-08T15:00:00.000Z', '2026-12-08T15:00:00.000Z'),
    ('01a25104-d1ab-702b-802b-00000000002b', 'ferias', '01a25104-d18b-700b-800b-00000000000b', '2026-12-08T15:00:00.000Z', '2026-12-08T15:00:00.000Z'),
    ('01a25104-d1ac-702c-802c-00000000002c', 'afastamento', '01a25104-d18c-700c-800c-00000000000c', '2026-12-08T15:00:00.000Z', '2026-12-08T15:00:00.000Z'),
    ('01a25104-d1ad-702d-802d-00000000002d', 'certificado', '01a25104-d18d-700d-800d-00000000000d', '2026-12-08T15:00:00.000Z', '2026-12-08T15:00:00.000Z');
