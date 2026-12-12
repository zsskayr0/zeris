-- F2: cidade de nascimento escolhida numa lista de municípios, não em texto livre.
-- A lista oficial (IBGE) entra numa migração própria, depois de autorizada; esta só cria a estrutura.
CREATE TABLE municipio (
    -- Código IBGE de 7 dígitos.
    codigo_ibge TEXT PRIMARY KEY CHECK (length(codigo_ibge) = 7 AND codigo_ibge NOT GLOB '*[^0-9]*'),
    nome        TEXT NOT NULL CHECK (length(trim(nome)) > 0),
    uf          TEXT NOT NULL CHECK (length(uf) = 2),
    -- Nome em minúsculas e sem acento, para a busca.
    nome_busca  TEXT NOT NULL
) STRICT;
CREATE INDEX municipio_por_uf ON municipio (uf, nome_busca);

-- O texto livre antigo (`nascimento_cidade`) fica como está; o código liga a pessoa ao município.
ALTER TABLE pessoa ADD COLUMN municipio_nascimento_ibge TEXT REFERENCES municipio (codigo_ibge);
