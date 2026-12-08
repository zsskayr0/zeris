-- 0007 — Ficha completa do funcionário (F1, fatia 1b, D29): matrícula #N, campos novos de
-- pessoa e vínculo, departamento, sindicato, contatos de emergência, dependentes, experiência,
-- benefícios, ocorrências mínimas (férias e afastamentos) e documentos (arquitetura §6, §9).
-- Só para frente: depois de aplicada em qualquer banco, esta migração não é mais editada.
--
-- Listas de domínio (escolaridade, cor/raça, UF…) são validadas pelo servidor
-- (`zeris_dominio::ficha`), não por CHECK: acrescentar um valor não exige reconstruir tabela.

-- ---------- acesso sensível: classe nova `sensivel` (cor/raça e deficiência) ----------
-- O CHECK da 0001 não conhece a classe nova: a tabela é recriada com o mesmo conteúdo.
CREATE TABLE acesso_sensivel_novo (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    ocorrido_em TEXT NOT NULL,
    usuario_id  TEXT NOT NULL REFERENCES usuario (id),
    classe      TEXT NOT NULL CHECK (classe IN (
                    'pessoal', 'saude', 'beneficios', 'remuneracao', 'bancario', 'disciplinar', 'sensivel')),
    tipo        TEXT NOT NULL CHECK (tipo IN ('documento', 'campo', 'zip', 'pacote', 'exportacao')),
    alvo        TEXT NOT NULL CHECK (json_valid(alvo)),
    request_id  TEXT
) STRICT;
INSERT INTO acesso_sensivel_novo (id, ocorrido_em, usuario_id, classe, tipo, alvo, request_id)
    SELECT id, ocorrido_em, usuario_id, classe, tipo, alvo, request_id FROM acesso_sensivel;
DROP TABLE acesso_sensivel;
ALTER TABLE acesso_sensivel_novo RENAME TO acesso_sensivel;
CREATE INDEX acesso_sensivel_por_usuario ON acesso_sensivel (usuario_id, ocorrido_em);
CREATE TRIGGER acesso_sensivel_sem_update BEFORE UPDATE ON acesso_sensivel
BEGIN
    SELECT RAISE(ABORT, 'acesso_sensivel é append-only');
END;
CREATE TRIGGER acesso_sensivel_sem_delete BEFORE DELETE ON acesso_sensivel
BEGIN
    SELECT RAISE(ABORT, 'acesso_sensivel é append-only');
END;

-- ---------- pessoa: campos novos (sem vigência; mudanças só na auditoria) ----------
-- Identificação
ALTER TABLE pessoa ADD COLUMN rg_orgao TEXT;
ALTER TABLE pessoa ADD COLUMN rg_uf TEXT;
ALTER TABLE pessoa ADD COLUMN genero TEXT;
ALTER TABLE pessoa ADD COLUMN estado_civil TEXT;
ALTER TABLE pessoa ADD COLUMN cnh_numero TEXT CHECK (cnh_numero IS NULL OR cnh_numero NOT GLOB '*[^0-9]*');
ALTER TABLE pessoa ADD COLUMN cnh_categoria TEXT;
ALTER TABLE pessoa ADD COLUMN nacionalidade TEXT;
-- Classe `sensivel`.
ALTER TABLE pessoa ADD COLUMN cor_raca TEXT;
ALTER TABLE pessoa ADD COLUMN nome_mae TEXT;
ALTER TABLE pessoa ADD COLUMN nome_pai TEXT;
ALTER TABLE pessoa ADD COLUMN nascimento_pais TEXT;
ALTER TABLE pessoa ADD COLUMN nascimento_uf TEXT;
ALTER TABLE pessoa ADD COLUMN nascimento_cidade TEXT;
-- Formação. `formacao_areas`: lista de textos em JSON.
ALTER TABLE pessoa ADD COLUMN escolaridade TEXT;
ALTER TABLE pessoa ADD COLUMN formacao_conclusao TEXT CHECK (formacao_conclusao IS NULL OR date(formacao_conclusao) = formacao_conclusao);
ALTER TABLE pessoa ADD COLUMN formacao_areas TEXT CHECK (formacao_areas IS NULL OR json_type(formacao_areas) = 'array');
-- Necessidades especiais (classe `sensivel`).
ALTER TABLE pessoa ADD COLUMN pcd INTEGER CHECK (pcd IS NULL OR pcd IN (0, 1));
ALTER TABLE pessoa ADD COLUMN pcd_tipo TEXT;
ALTER TABLE pessoa ADD COLUMN pcd_observacao TEXT;
-- Documentos de trabalho
ALTER TABLE pessoa ADD COLUMN pis TEXT CHECK (pis IS NULL OR (length(pis) = 11 AND pis NOT GLOB '*[^0-9]*'));
ALTER TABLE pessoa ADD COLUMN ctps_numero TEXT;
ALTER TABLE pessoa ADD COLUMN ctps_serie TEXT;
ALTER TABLE pessoa ADD COLUMN ctps_uf TEXT;
ALTER TABLE pessoa ADD COLUMN registro_numero TEXT;
ALTER TABLE pessoa ADD COLUMN registro_conselho TEXT;
ALTER TABLE pessoa ADD COLUMN registro_uf TEXT;
ALTER TABLE pessoa ADD COLUMN aposentado INTEGER CHECK (aposentado IS NULL OR aposentado IN (0, 1));
ALTER TABLE pessoa ADD COLUMN seguro_desemprego INTEGER CHECK (seguro_desemprego IS NULL OR seguro_desemprego IN (0, 1));
-- Endereço estruturado (o `endereco` livre da 0006 continua, para o que já foi digitado).
ALTER TABLE pessoa ADD COLUMN cep TEXT CHECK (cep IS NULL OR (length(cep) = 8 AND cep NOT GLOB '*[^0-9]*'));
ALTER TABLE pessoa ADD COLUMN logradouro TEXT;
ALTER TABLE pessoa ADD COLUMN endereco_numero TEXT;
ALTER TABLE pessoa ADD COLUMN complemento TEXT;
ALTER TABLE pessoa ADD COLUMN bairro TEXT;
ALTER TABLE pessoa ADD COLUMN cidade TEXT;
ALTER TABLE pessoa ADD COLUMN uf TEXT;
-- Contato
ALTER TABLE pessoa ADD COLUMN whatsapp TEXT;
ALTER TABLE pessoa ADD COLUMN whatsapp_mesmo_telefone INTEGER CHECK (whatsapp_mesmo_telefone IS NULL OR whatsapp_mesmo_telefone IN (0, 1));
ALTER TABLE pessoa ADD COLUMN telefone_alternativo TEXT;
-- Bancário
ALTER TABLE pessoa ADD COLUMN tipo_conta TEXT;
ALTER TABLE pessoa ADD COLUMN pix_tipo TEXT;

CREATE UNIQUE INDEX pessoa_por_pis ON pessoa (pis) WHERE pis IS NOT NULL;

-- ---------- cadastros novos (escrita só da Direção) ----------
CREATE TABLE departamento (
    id            TEXT PRIMARY KEY,
    nome          TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(trim(nome)) > 0),
    ativo         INTEGER NOT NULL DEFAULT 1 CHECK (ativo IN (0, 1)),
    criado_em     TEXT NOT NULL,
    atualizado_em TEXT NOT NULL
) STRICT;

CREATE TABLE sindicato (
    id            TEXT PRIMARY KEY,
    nome          TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(trim(nome)) > 0),
    cnpj          TEXT CHECK (cnpj IS NULL OR (length(cnpj) = 14 AND cnpj NOT GLOB '*[^0-9]*')),
    ativo         INTEGER NOT NULL DEFAULT 1 CHECK (ativo IN (0, 1)),
    criado_em     TEXT NOT NULL,
    atualizado_em TEXT NOT NULL
) STRICT;

ALTER TABLE cargo ADD COLUMN cbo TEXT CHECK (cbo IS NULL OR (length(cbo) = 6 AND cbo NOT GLOB '*[^0-9]*'));

-- ---------- vínculo: campos novos ----------
-- Código do empregado no sistema da contabilidade (Onvio), útil no pacote da F3.
ALTER TABLE vinculo RENAME COLUMN matricula TO codigo_contabilidade;

-- ---------- matrícula #N do vínculo (D29, revista) ----------
-- Número que o usuário vê, separado da chave: um por vínculo (a pessoa readmitida tem dois, e
-- o antigo continua associado a ela). Sequencial, único e nunca reaproveitado.
-- Forma escolhida: `RENAME COLUMN` (acima) + `ADD COLUMN`, sem reconstruir `vinculo`, que é
-- referenciada por várias tabelas e tem triggers; o rename reescreve sozinho índices e triggers
-- que citem a coluna (a 0006 não tem nenhum). `ADD COLUMN` não aceita `UNIQUE` nem um `NOT NULL`
-- que dependa do tipo: a unicidade fica no índice e a obrigatoriedade nos triggers.
ALTER TABLE vinculo ADD COLUMN matricula INTEGER CHECK (matricula IS NULL OR matricula >= 1);
-- Vínculos já existentes (só fictícios, ADR 0016): numerados pela admissão (sem data por último)
-- e, no empate, pela ordem de criação (UUIDv7).
UPDATE vinculo SET matricula = (
    SELECT count(*) FROM vinculo v2
    WHERE (coalesce(v2.inicio, '9999-12-31'), v2.id) <= (coalesce(vinculo.inicio, '9999-12-31'), vinculo.id));
CREATE UNIQUE INDEX vinculo_por_matricula ON vinculo (matricula);
-- Obrigatória para CLT, informal e contrato; opcional para o externo/extra.
CREATE TRIGGER vinculo_matricula_obrigatoria_ins BEFORE INSERT ON vinculo
WHEN NEW.matricula IS NULL AND NEW.tipo <> 'externo_extra'
BEGIN SELECT RAISE(ABORT, 'vínculo sem matrícula'); END;
CREATE TRIGGER vinculo_matricula_obrigatoria_upd BEFORE UPDATE OF matricula, tipo ON vinculo
WHEN NEW.matricula IS NULL AND NEW.tipo <> 'externo_extra'
BEGIN SELECT RAISE(ABORT, 'vínculo sem matrícula'); END;

-- Todo número já usado, mesmo de vínculo encerrado ou corrigido: nunca volta.
CREATE TABLE matricula_usada (
    numero     INTEGER PRIMARY KEY CHECK (numero >= 1),
    vinculo_id TEXT NOT NULL REFERENCES vinculo (id),
    usada_em   TEXT NOT NULL
) STRICT;
INSERT INTO matricula_usada (numero, vinculo_id, usada_em)
    SELECT matricula, id, criado_em FROM vinculo WHERE matricula IS NOT NULL;
CREATE TRIGGER matricula_usada_sem_update BEFORE UPDATE ON matricula_usada
BEGIN SELECT RAISE(ABORT, 'matricula_usada é append-only'); END;
CREATE TRIGGER matricula_usada_sem_delete BEFORE DELETE ON matricula_usada
BEGIN SELECT RAISE(ABORT, 'matricula_usada é append-only'); END;
-- Início das atividades (pode diferir da admissão, que é o `inicio`).
ALTER TABLE vinculo ADD COLUMN inicio_atividades TEXT CHECK (inicio_atividades IS NULL OR date(inicio_atividades) = inicio_atividades);
ALTER TABLE vinculo ADD COLUMN primeiro_emprego INTEGER CHECK (primeiro_emprego IS NULL OR primeiro_emprego IN (0, 1));
-- Exame admissional (ASO); o documento fica ligado ao vínculo (`documento_ligacao`).
ALTER TABLE vinculo ADD COLUMN aso_data TEXT CHECK (aso_data IS NULL OR date(aso_data) = aso_data);
ALTER TABLE vinculo ADD COLUMN sindicato_id TEXT REFERENCES sindicato (id);
-- Só o que a casa informa [PENDENTE: regra de contribuição sindical, D29].
ALTER TABLE vinculo ADD COLUMN contribuicao_situacao TEXT NOT NULL DEFAULT 'nao_informado'
    CHECK (contribuicao_situacao IN ('autorizada', 'nao_autorizada', 'nao_informado'));
ALTER TABLE vinculo ADD COLUMN contribuicao_valor_centavos INTEGER CHECK (contribuicao_valor_centavos IS NULL OR contribuicao_valor_centavos >= 0);
-- Base 1/10000 (100,00% = 10000).
ALTER TABLE vinculo ADD COLUMN contribuicao_percentual INTEGER CHECK (contribuicao_percentual IS NULL OR contribuicao_percentual BETWEEN 0 AND 10000);
ALTER TABLE vinculo ADD COLUMN contribuicao_observacao TEXT;

ALTER TABLE vinculo_cargo ADD COLUMN cargo_confianca INTEGER NOT NULL DEFAULT 0 CHECK (cargo_confianca IN (0, 1));

-- Departamento do vínculo, com vigência (pode ficar sem departamento).
CREATE TABLE vinculo_departamento (
    id              TEXT PRIMARY KEY,
    vinculo_id      TEXT NOT NULL REFERENCES vinculo (id),
    inicio          TEXT NOT NULL CHECK (date(inicio) = inicio),
    fim             TEXT CHECK (fim IS NULL OR (date(fim) = fim AND fim > inicio)),
    departamento_id TEXT NOT NULL REFERENCES departamento (id)
) STRICT;
CREATE INDEX vinculo_departamento_por_vinculo ON vinculo_departamento (vinculo_id, inicio);
CREATE TRIGGER vinculo_departamento_sem_sobreposicao_ins BEFORE INSERT ON vinculo_departamento
WHEN EXISTS (SELECT 1 FROM vinculo_departamento o WHERE o.vinculo_id = NEW.vinculo_id
    AND o.inicio < coalesce(NEW.fim, '9999-12-31') AND NEW.inicio < coalesce(o.fim, '9999-12-31'))
BEGIN SELECT RAISE(ABORT, 'vigência sobreposta em vinculo_departamento'); END;
CREATE TRIGGER vinculo_departamento_sem_sobreposicao_upd BEFORE UPDATE OF vinculo_id, inicio, fim ON vinculo_departamento
WHEN EXISTS (SELECT 1 FROM vinculo_departamento o WHERE o.vinculo_id = NEW.vinculo_id AND o.id <> NEW.id
    AND o.inicio < coalesce(NEW.fim, '9999-12-31') AND NEW.inicio < coalesce(o.fim, '9999-12-31'))
BEGIN SELECT RAISE(ABORT, 'vigência sobreposta em vinculo_departamento'); END;

-- ---------- tabelas filhas da pessoa ----------
CREATE TABLE pessoa_contato_emergencia (
    id            TEXT PRIMARY KEY,
    pessoa_id     TEXT NOT NULL REFERENCES pessoa (id),
    nome          TEXT NOT NULL CHECK (length(trim(nome)) > 0),
    relacao       TEXT,
    celular       TEXT NOT NULL CHECK (length(trim(celular)) > 0),
    ordem         INTEGER NOT NULL DEFAULT 1 CHECK (ordem >= 1),
    criado_em     TEXT NOT NULL,
    atualizado_em TEXT NOT NULL
) STRICT;
CREATE INDEX pessoa_contato_emergencia_por_pessoa ON pessoa_contato_emergencia (pessoa_id, ordem);

-- A idade é calculada na leitura, nunca gravada.
CREATE TABLE pessoa_dependente (
    id              TEXT PRIMARY KEY,
    pessoa_id       TEXT NOT NULL REFERENCES pessoa (id),
    nome            TEXT NOT NULL CHECK (length(trim(nome)) > 0),
    relacao         TEXT NOT NULL CHECK (relacao IN ('filho', 'conjuge', 'outro')),
    data_nascimento TEXT CHECK (data_nascimento IS NULL OR date(data_nascimento) = data_nascimento),
    cpf             TEXT CHECK (cpf IS NULL OR (length(cpf) = 11 AND cpf NOT GLOB '*[^0-9]*')),
    criado_em       TEXT NOT NULL,
    atualizado_em   TEXT NOT NULL
) STRICT;
CREATE INDEX pessoa_dependente_por_pessoa ON pessoa_dependente (pessoa_id);

-- ---------- período de experiência ----------
-- [PENDENTE, D29] Limites legais de duração e de prorrogações não são impostos aqui.
CREATE TABLE vinculo_experiencia (
    id            TEXT PRIMARY KEY,
    vinculo_id    TEXT NOT NULL UNIQUE REFERENCES vinculo (id),
    inicio        TEXT NOT NULL CHECK (date(inicio) = inicio),
    duracao_dias  INTEGER NOT NULL CHECK (duracao_dias >= 1),
    -- Último dia (inclusive), calculado pelo servidor e gravado.
    termino       TEXT NOT NULL CHECK (date(termino) = termino AND termino >= inicio),
    observacao    TEXT,
    versao        INTEGER NOT NULL DEFAULT 1 CHECK (versao >= 1),
    criado_em     TEXT NOT NULL,
    atualizado_em TEXT NOT NULL
) STRICT;

CREATE TABLE vinculo_experiencia_prorrogacao (
    id               TEXT PRIMARY KEY,
    experiencia_id   TEXT NOT NULL REFERENCES vinculo_experiencia (id),
    data_prorrogacao TEXT NOT NULL CHECK (date(data_prorrogacao) = data_prorrogacao),
    novo_termino     TEXT NOT NULL CHECK (date(novo_termino) = novo_termino),
    observacao       TEXT,
    criado_em        TEXT NOT NULL
) STRICT;
CREATE INDEX vinculo_experiencia_prorrogacao_por_experiencia ON vinculo_experiencia_prorrogacao (experiencia_id, novo_termino);

-- ---------- benefícios (antecipados da fatia 2) ----------
-- Vigência `[inicio, fim)`; VA e VT podem correr juntos. Elegibilidade e valores: F3 (D18).
CREATE TABLE vinculo_beneficio (
    id            TEXT PRIMARY KEY,
    vinculo_id    TEXT NOT NULL REFERENCES vinculo (id),
    tipo          TEXT NOT NULL CHECK (tipo IN ('va', 'vt', 'outro')),
    modalidade    TEXT,
    quantidade    INTEGER CHECK (quantidade IS NULL OR quantidade >= 0),
    descricao     TEXT,
    inicio        TEXT NOT NULL CHECK (date(inicio) = inicio),
    fim           TEXT CHECK (fim IS NULL OR (date(fim) = fim AND fim > inicio)),
    versao        INTEGER NOT NULL DEFAULT 1 CHECK (versao >= 1),
    criado_em     TEXT NOT NULL,
    atualizado_em TEXT NOT NULL
) STRICT;
CREATE INDEX vinculo_beneficio_por_vinculo ON vinculo_beneficio (vinculo_id, inicio);

-- ---------- ocorrências mínimas: férias e afastamentos (arquitetura §6) ----------
CREATE TABLE ocorrencia_tipo (
    id                  TEXT PRIMARY KEY,
    nome                TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(trim(nome)) > 0),
    atalho              TEXT,
    -- Enum fechado no código (`zeris_dominio::ficha::EfeitoOcorrencia`); imutável depois do uso.
    efeito              TEXT NOT NULL,
    classe_sensibilidade TEXT NOT NULL CHECK (classe_sensibilidade IN (
                            'geral', 'pessoal', 'saude', 'beneficios', 'remuneracao', 'bancario',
                            'disciplinar', 'sensivel')),
    ativo               INTEGER NOT NULL DEFAULT 1 CHECK (ativo IN (0, 1)),
    criado_em           TEXT NOT NULL,
    atualizado_em       TEXT NOT NULL
) STRICT;

-- Período declarado `[inicio, fim]` (fim inclusive; nulo = afastamento sem data de volta).
-- `ocorrencia_dia` (dias por competência) chega com a F2.
CREATE TABLE ocorrencia (
    id             TEXT PRIMARY KEY,
    vinculo_id     TEXT NOT NULL REFERENCES vinculo (id),
    tipo_id        TEXT NOT NULL REFERENCES ocorrencia_tipo (id),
    inicio         TEXT NOT NULL CHECK (date(inicio) = inicio),
    fim            TEXT CHECK (fim IS NULL OR (date(fim) = fim AND fim >= inicio)),
    observacao     TEXT,
    origem         TEXT NOT NULL DEFAULT 'manual' CHECK (origem IN ('manual', 'legado_planilha', 'marqponto')),
    ref_externa    TEXT,
    registrado_em  TEXT NOT NULL,
    registrado_por TEXT REFERENCES usuario (id),
    versao         INTEGER NOT NULL DEFAULT 1 CHECK (versao >= 1),
    -- Exclusão lógica (a linha fica para a auditoria).
    excluida_em    TEXT
) STRICT;
CREATE INDEX ocorrencia_por_vinculo ON ocorrencia (vinculo_id, inicio);

-- Dados próprios das férias. O gozo é o período da ocorrência.
-- [PENDENTE, D29] Cálculo de período aquisitivo e concessivo, vencimento e saldo.
CREATE TABLE ocorrencia_ferias (
    ocorrencia_id     TEXT PRIMARY KEY REFERENCES ocorrencia (id),
    aquisitivo_inicio TEXT CHECK (aquisitivo_inicio IS NULL OR date(aquisitivo_inicio) = aquisitivo_inicio),
    aquisitivo_fim    TEXT CHECK (aquisitivo_fim IS NULL OR date(aquisitivo_fim) = aquisitivo_fim),
    dias              INTEGER CHECK (dias IS NULL OR dias >= 1),
    abono_pecuniario  INTEGER NOT NULL DEFAULT 0 CHECK (abono_pecuniario IN (0, 1)),
    CHECK (aquisitivo_inicio IS NULL OR aquisitivo_fim IS NULL OR aquisitivo_fim >= aquisitivo_inicio)
) STRICT;

-- Tipos iniciais [HIPÓTESE, editáveis]. Afastamento médico é `saude` (sem CID).
INSERT INTO ocorrencia_tipo (id, nome, efeito, classe_sensibilidade, criado_em, atualizado_em) VALUES
    ('01a25104-d180-7000-8000-000000000000', 'Férias', 'ferias', 'geral', '2026-12-07T15:00:00.000Z', '2026-12-07T15:00:00.000Z'),
    ('01a25104-d181-7001-8001-000000000001', 'Afastamento por doença', 'afastamento', 'saude', '2026-12-07T15:00:00.000Z', '2026-12-07T15:00:00.000Z'),
    ('01a25104-d182-7002-8002-000000000002', 'Acidente de trabalho', 'afastamento', 'saude', '2026-12-07T15:00:00.000Z', '2026-12-07T15:00:00.000Z'),
    ('01a25104-d183-7003-8003-000000000003', 'Licença-maternidade', 'afastamento', 'saude', '2026-12-07T15:00:00.000Z', '2026-12-07T15:00:00.000Z'),
    ('01a25104-d184-7004-8004-000000000004', 'Licença-paternidade', 'afastamento', 'geral', '2026-12-07T15:00:00.000Z', '2026-12-07T15:00:00.000Z'),
    ('01a25104-d185-7005-8005-000000000005', 'Licença não remunerada', 'afastamento', 'geral', '2026-12-07T15:00:00.000Z', '2026-12-07T15:00:00.000Z'),
    ('01a25104-d186-7006-8006-000000000006', 'Outro afastamento', 'afastamento', 'geral', '2026-12-07T15:00:00.000Z', '2026-12-07T15:00:00.000Z');

-- ---------- documentos (arquitetura §9, ADR 0003) ----------
CREATE TABLE documento_categoria (
    id                   TEXT PRIMARY KEY,
    nome                 TEXT NOT NULL UNIQUE COLLATE NOCASE CHECK (length(trim(nome)) > 0),
    classe_sensibilidade TEXT NOT NULL CHECK (classe_sensibilidade IN (
                             'geral', 'pessoal', 'saude', 'beneficios', 'remuneracao', 'bancario',
                             'disciplinar', 'sensivel')),
    exige_validade       INTEGER NOT NULL DEFAULT 0 CHECK (exige_validade IN (0, 1)),
    -- Preenchida pelo usuário depois de orientação jurídica ou contábil; nunca por padrão.
    retencao             TEXT,
    ordem                INTEGER NOT NULL DEFAULT 100,
    ativa                INTEGER NOT NULL DEFAULT 1 CHECK (ativa IN (0, 1)),
    criado_em            TEXT NOT NULL,
    atualizado_em        TEXT NOT NULL
) STRICT;

-- Categorias iniciais da especificação 1b [RECOMENDAÇÃO, editáveis; classes HIPÓTESE].
INSERT INTO documento_categoria (id, nome, classe_sensibilidade, exige_validade, ordem, criado_em, atualizado_em) VALUES
    ('01a25104-d187-7007-8007-000000000007', 'Pessoais/Identidade', 'pessoal', 0, 10, '2026-12-07T15:00:00.000Z', '2026-12-07T15:00:00.000Z'),
    ('01a25104-d188-7008-8008-000000000008', 'Admissionais', 'pessoal', 0, 20, '2026-12-07T15:00:00.000Z', '2026-12-07T15:00:00.000Z'),
    ('01a25104-d189-7009-8009-000000000009', 'ASO', 'saude', 1, 30, '2026-12-07T15:00:00.000Z', '2026-12-07T15:00:00.000Z'),
    ('01a25104-d18a-700a-800a-00000000000a', 'Contrato e aditivos', 'pessoal', 0, 40, '2026-12-07T15:00:00.000Z', '2026-12-07T15:00:00.000Z'),
    ('01a25104-d18b-700b-800b-00000000000b', 'Férias', 'geral', 0, 50, '2026-12-07T15:00:00.000Z', '2026-12-07T15:00:00.000Z'),
    ('01a25104-d18c-700c-800c-00000000000c', 'Afastamento', 'saude', 0, 60, '2026-12-07T15:00:00.000Z', '2026-12-07T15:00:00.000Z'),
    ('01a25104-d18d-700d-800d-00000000000d', 'Certificado', 'geral', 0, 70, '2026-12-07T15:00:00.000Z', '2026-12-07T15:00:00.000Z'),
    ('01a25104-d18e-700e-800e-00000000000e', 'Outros', 'pessoal', 0, 90, '2026-12-07T15:00:00.000Z', '2026-12-07T15:00:00.000Z');

CREATE TABLE documento (
    id                   TEXT PRIMARY KEY,
    -- Nulo enquanto "a classificar" (fatia 3).
    pessoa_id            TEXT REFERENCES pessoa (id),
    categoria_id         TEXT NOT NULL REFERENCES documento_categoria (id),
    titulo               TEXT NOT NULL CHECK (length(trim(titulo)) > 0),
    data_referencia      TEXT CHECK (data_referencia IS NULL OR date(data_referencia) = data_referencia),
    valido_ate           TEXT CHECK (valido_ate IS NULL OR date(valido_ate) = valido_ate),
    -- Herdada da categoria; pode ser elevada, nunca rebaixada para `geral`.
    classe_sensibilidade TEXT NOT NULL CHECK (classe_sensibilidade IN (
                             'geral', 'pessoal', 'saude', 'beneficios', 'remuneracao', 'bancario',
                             'disciplinar', 'sensivel')),
    estado               TEXT NOT NULL DEFAULT 'ativo' CHECK (estado IN ('a_classificar', 'ativo', 'lixeira', 'descartado')),
    origem               TEXT NOT NULL DEFAULT 'upload' CHECK (origem IN ('upload', 'celular', 'compartilhamento', 'importacao_drive')),
    caminho_origem       TEXT,
    observacao           TEXT,
    versao               INTEGER NOT NULL DEFAULT 1 CHECK (versao >= 1),
    criado_em            TEXT NOT NULL,
    criado_por           TEXT REFERENCES usuario (id),
    atualizado_em        TEXT NOT NULL,
    lixeira_em           TEXT,
    CHECK ((estado = 'lixeira') = (lixeira_em IS NOT NULL))
) STRICT;
CREATE INDEX documento_por_pessoa ON documento (pessoa_id, estado);

-- Nova versão não apaga a anterior.
CREATE TABLE documento_versao (
    id            TEXT PRIMARY KEY,
    documento_id  TEXT NOT NULL REFERENCES documento (id),
    n             INTEGER NOT NULL CHECK (n >= 1),
    blob_sha256   TEXT NOT NULL REFERENCES blob (sha256),
    nome_original TEXT,
    enviado_em    TEXT NOT NULL,
    enviado_por   TEXT REFERENCES usuario (id),
    UNIQUE (documento_id, n)
) STRICT;

-- n:m com vínculo, experiência, ocorrência (e, depois, lançamento e fechamento).
CREATE TABLE documento_ligacao (
    id           TEXT PRIMARY KEY,
    documento_id TEXT NOT NULL REFERENCES documento (id),
    alvo_tipo    TEXT NOT NULL CHECK (alvo_tipo IN ('vinculo', 'experiencia', 'ocorrencia', 'lancamento', 'fechamento')),
    alvo_id      TEXT NOT NULL,
    criado_em    TEXT NOT NULL,
    UNIQUE (documento_id, alvo_tipo, alvo_id)
) STRICT;
CREATE INDEX documento_ligacao_por_alvo ON documento_ligacao (alvo_tipo, alvo_id);

-- Arquivo recebido e ainda não ligado a um documento: só quem enviou pode usá-lo, por 24 h.
CREATE TABLE arquivo_enviado (
    sha256     TEXT NOT NULL REFERENCES blob (sha256),
    usuario_id TEXT NOT NULL REFERENCES usuario (id),
    enviado_em TEXT NOT NULL,
    expira_em  TEXT NOT NULL,
    PRIMARY KEY (sha256, usuario_id)
) STRICT;
