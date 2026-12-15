// Falso da Folha do mês (F3, D44) sobre o contrato. Nomes, horas, rótulos e códigos fictícios.
import type { CelulaHoras, ColunaFolha, ComplementoFolha, FolhaDoMes, LinhaFolha, RubricasFolha } from "@/api/folha";
import { pronto, type Resposta, usuario } from "@/teste/servidor";

const json = (status: number, corpo?: unknown): Resposta => ({ status, corpo });
const celula = (texto = "", como_chegou: CelulaHoras["como_chegou"] = []): CelulaHoras => ({ texto, como_chegou, minutos: texto ? 1 : 0 });
export const COLUNAS: ColunaFolha[] = [
  { medida: "adicional_noturno", rotulo: "Adicional noturno", codigo: "11" },
  { medida: "he_feriado", rotulo: "Extra em feriado", codigo: "12" },
  { medida: "dias_faltas", rotulo: "Dias de falta", codigo: "13" },
  { medida: "horas_falta_parcial", rotulo: "Falta parcial", codigo: "14" },
  { medida: "he_comum", rotulo: "Extra comum", codigo: "15" },
  { medida: "feriado_trabalhado", rotulo: "Feriado trabalhado", codigo: null },
];

const linha = (id: string, nome: string, extra: Partial<LinhaFolha["celulas"]> = {}): LinhaFolha => ({
  vinculo_id: id,
  pessoa_id: `p-${id}`,
  nome,
  avisos: [],
  mudou_depois_da_aprovacao: false,
  ajustes: [],
  celulas: {
    adicional_noturno: celula(),
    he_feriado: celula(),
    dias_faltas: { dias: 0, datas: [] },
    horas_falta_parcial: celula(),
    he_comum: celula(),
    feriado_trabalhado: celula(),
    ...extra,
  },
});

export function criarBancoFolha(): FolhaDoMes {
  return {
    colunas: COLUNAS,
    competencia: "2026-12",
    situacao: "rascunho",
    avisos: ["rascunho: o fechamento da competência ainda não foi aprovado"],
    linhas: [
      linha("v-1", "ALICE FICTÍCIA", {
        adicional_noturno: celula("014:00", [{ data: "2026-12-02", texto: "plantão N", minutos: 420 }, { data: "2026-12-04", texto: "plantão N", minutos: 420 }]),
        dias_faltas: { dias: 2, datas: ["08/12/2026", "10/12/2026"] },
      }),
      linha("v-2", "BRUNO EXEMPLO", { he_comum: celula("012:00", [{ data: "2026-12-06", texto: "extra", minutos: 720 }]) }),
    ],
  };
}

export function criarComplemento(): ComplementoFolha {
  return {
    colunas: COLUNAS,
    competencia: "2026-12",
    versao_enviada: 1,
    versao: 2,
    avisos: [],
    linhas: [
      {
        vinculo_id: "v-1",
        pessoa_id: "p-v-1",
        nome: "ALICE FICTÍCIA",
        versao_base: 1,
        celulas: {
          adicional_noturno: { antes: "014:00", agora: "007:00", diferenca: "-007:00", antes_minutos: 840, agora_minutos: 420, diferenca_minutos: -420 },
          dias_faltas: { antes_dias: 2, agora_dias: 3, diferenca_dias: 1, datas_novas: ["12/12/2026"], datas_removidas: [] },
        },
      },
    ],
  };
}

export function rotasFolha(b: FolhaDoMes, extra: { complemento?: ComplementoFolha; marcas?: number[] } = {}) {
  const c = extra.complemento;
  let rubricas: RubricasFolha = { versao: 1, colunas: b.colunas };
  return {
    "GET /api/v1/folha-rubricas": () => json(200, rubricas),
    "PUT /api/v1/folha-rubricas": async (r: Request) => {
      const p = (await r.clone().json()) as RubricasFolha;
      if (p.versao !== rubricas.versao) return json(409, { erro: "versao_mudou", mensagem: "as rubricas mudaram" });
      rubricas = { versao: p.versao + 1, colunas: p.colunas };
      b.colunas = p.colunas;
      return json(200, rubricas);
    },
    "GET /api/v1/fechamentos/:competencia": (_r: Request, { competencia }: Record<string, string>) =>
      json(200, { competencia, estado: c ? "enviado" : "rascunho", versao: c?.versao ?? null, enviado_versao: c?.versao_enviada ?? null }),
    "GET /api/v1/folha/:competencia/complemento": () => json(200, c),
    "PUT /api/v1/folha/:competencia/complemento/:id": async (r: Request) => {
      const { lancado, versao } = (await r.clone().json()) as { lancado: boolean; versao: number };
      extra.marcas?.push(versao);
      c!.linhas = c!.linhas.map((l) => ({ ...l, lancado: lancado ? { em: "2026-12-14T12:00:00.000Z", por: "Direção Fictícia" } : null }));
      return json(200, c);
    },
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => json(200, { ...usuario("direcao"), foto: null }),
    "GET /api/v1/sistema/protecao": () => json(200, { situacao: "em_dia", protegido_ate: null }),
    "GET /api/v1/documentos/a-classificar": () => json(200, { total: 0, itens: [], proximo_cursor: null }),
    "GET /api/v1/folha/:competencia": (_r: Request, { competencia }: Record<string, string>) => json(200, { ...b, competencia }),
    "PUT /api/v1/folha/:competencia/linhas/:id": async (r: Request, { id }: Record<string, string>) => {
      const { lancado } = (await r.clone().json()) as { lancado: boolean };
      b.linhas = b.linhas.map((l) => (l.vinculo_id === id ? { ...l, lancado: lancado ? { em: "2026-12-14T12:00:00.000Z", por: "Direção Fictícia", mudou: false } : null } : l));
      return json(200, b);
    },
  };
}
