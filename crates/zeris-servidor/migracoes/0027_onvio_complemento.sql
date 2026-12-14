-- F3: Complemento do pacote Onvio, o que mudou depois do envio.

-- Qual versão foi enviada: a mais nova criada até a hora do envio.
ALTER TABLE fechamento ADD COLUMN enviado_versao INTEGER CHECK (enviado_versao IS NULL OR enviado_versao >= 1);
UPDATE fechamento SET enviado_versao = (
    SELECT max(v.versao) FROM fechamento_versao v
     WHERE v.competencia = fechamento.competencia AND v.criado_em <= fechamento.enviado_em
) WHERE estado = 'enviado';

-- Linha do complemento digitada no Onvio, por pessoa e por versão.
CREATE TABLE onvio_complemento_lancado (
    competencia TEXT NOT NULL,
    vinculo_id  TEXT NOT NULL REFERENCES vinculo (id),
    versao      INTEGER NOT NULL CHECK (versao >= 2),
    lancado_em  TEXT NOT NULL,
    lancado_por TEXT NOT NULL REFERENCES usuario (id),
    PRIMARY KEY (competencia, vinculo_id, versao)
) STRICT;
