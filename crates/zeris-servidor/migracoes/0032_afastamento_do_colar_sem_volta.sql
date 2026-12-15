-- Correção de dados: o "Colar linhas" gravava `fim = inicio` quando a coluna "até" vinha vazia,
-- também para afastamento, onde vazio quer dizer "sem volta" (período aberto). Reabre só o que
-- veio do colar (a criação auditada com `lote_id`, que a criação avulsa não tem), é afastamento,
-- ainda vale um dia só, não foi mexido depois da criação e nasceu a partir de 15/12/2026.
-- `origem` da ocorrência é 'manual' para todos os caminhos de criação: não distingue o colar.

CREATE TEMP TABLE reabrir_afastamento AS
SELECT o.id AS id, o.vinculo_id AS vinculo_id, v.pessoa_id AS pessoa_id, o.tipo_id AS tipo_id,
       t.nome AS tipo_nome, t.classe_sensibilidade AS classe, o.inicio AS inicio, o.versao AS versao,
       substr(o.inicio, 9, 2) || '/' || substr(o.inicio, 6, 2) || '/' || substr(o.inicio, 1, 4) AS inicio_br
FROM ocorrencia o
JOIN ocorrencia_tipo t ON t.id = o.tipo_id
JOIN vinculo v ON v.id = o.vinculo_id
WHERE o.fim = o.inicio
  AND o.excluida_em IS NULL
  AND o.origem = 'manual'
  AND t.efeito = 'afastamento'
  AND o.registrado_em >= '2026-12-15'
  AND EXISTS (SELECT 1 FROM auditoria a
              WHERE a.entidade = 'ocorrencia' AND a.entidade_id = o.id
                AND a.acao = 'criacao' AND a.lote_id IS NOT NULL)
  AND NOT EXISTS (SELECT 1 FROM auditoria a
                  WHERE a.entidade = 'ocorrencia' AND a.entidade_id = o.id AND a.acao <> 'criacao');

INSERT INTO auditoria (ocorrido_em, usuario_id, acao, entidade, entidade_id, antes, depois, motivo, origem)
SELECT strftime('%Y-%m-%dT%H:%M:%fZ', 'now'), NULL, 'correcao', 'ocorrencia', r.id,
       json_object('pessoa_id', r.pessoa_id, 'vinculo_id', r.vinculo_id, 'classe', r.classe,
                   'resumo', r.tipo_nome || ' em ' || r.inicio_br, 'tipo_id', r.tipo_id,
                   'inicio', r.inicio, 'fim', r.inicio, 'versao', r.versao),
       json_object('pessoa_id', r.pessoa_id, 'vinculo_id', r.vinculo_id, 'classe', r.classe,
                   'resumo', r.tipo_nome || ' desde ' || r.inicio_br, 'tipo_id', r.tipo_id,
                   'inicio', r.inicio, 'fim', NULL, 'versao', r.versao + 1),
       'correção do colar: afastamento sem volta', 'sistema'
FROM reabrir_afastamento r;

-- `dias_derivados_em` vazio faz o arranque refazer os dias afetados (ocorrencia_dia).
UPDATE ocorrencia
SET fim = NULL, versao = versao + 1, dias_derivados_em = NULL
WHERE id IN (SELECT id FROM reabrir_afastamento);

DROP TABLE reabrir_afastamento;
