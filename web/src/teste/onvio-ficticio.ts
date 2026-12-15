// Falso do pacote Onvio (F3, fatia 4) sobre o contrato. Nomes e horas fictícios.
import type { CelulaHoras, ComplementoOnvio, LinhaOnvio, PacoteOnvio } from "@/api/onvio";
import { pronto, type Resposta, usuario } from "@/teste/servidor";

const json = (status: number, corpo?: unknown): Resposta => ({ status, corpo });
const celula = (texto = "", como_chegou: CelulaHoras["como_chegou"] = []): CelulaHoras => ({ texto, como_chegou, minutos: texto ? 1 : 0 });
const linha = (id: string, nome: string, extra: Partial<LinhaOnvio["celulas"]> = {}): LinhaOnvio => ({
  vinculo_id: id,
  pessoa_id: `p-${id}`,
  nome,
  avisos: [],
  mudou_depois_da_aprovacao: false,
  celulas: {
    adicional_noturno: celula(),
    horas_extras_100: celula(),
    dias_faltas: { dias: 0, datas: [] },
    horas_falta_parcial: celula(),
    horas_extras_60: celula(),
    feriado_trabalhado: celula(),
    ...extra,
  },
});

export function criarBancoOnvio(): PacoteOnvio {
  return {
    competencia: "2026-12",
    situacao: "rascunho",
    avisos: ["rascunho: o fechamento da competência ainda não foi aprovado"],
    linhas: [
      linha("v-1", "ALICE FICTÍCIA", {
        adicional_noturno: celula("014:00", [{ data: "2026-12-02", texto: "plantão N", minutos: 420 }, { data: "2026-12-04", texto: "plantão N", minutos: 420 }]),
        dias_faltas: { dias: 2, datas: ["08/12/2026", "10/12/2026"] },
      }),
      linha("v-2", "BRUNO EXEMPLO", { horas_extras_60: celula("012:00", [{ data: "2026-12-06", texto: "extra", minutos: 720 }]) }),
    ],
  };
}

export function criarComplemento(): ComplementoOnvio {
  return {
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

export function rotasOnvio(b: PacoteOnvio, extra: { complemento?: ComplementoOnvio; marcas?: number[] } = {}) {
  const c = extra.complemento;
  return {
    "GET /api/v1/fechamentos/:competencia": (_r: Request, { competencia }: Record<string, string>) =>
      json(200, { competencia, estado: c ? "enviado" : "rascunho", versao: c?.versao ?? null, enviado_versao: c?.versao_enviada ?? null }),
    "GET /api/v1/onvio/:competencia/complemento": () => json(200, c),
    "PUT /api/v1/onvio/:competencia/complemento/:id": async (r: Request) => {
      const { lancado, versao } = (await r.clone().json()) as { lancado: boolean; versao: number };
      extra.marcas?.push(versao);
      c!.linhas = c!.linhas.map((l) => ({ ...l, lancado: lancado ? { em: "2026-12-14T12:00:00.000Z", por: "Direção Fictícia" } : null }));
      return json(200, c);
    },
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => json(200, { ...usuario("direcao"), foto: null }),
    "GET /api/v1/sistema/protecao": () => json(200, { situacao: "em_dia", protegido_ate: null }),
    "GET /api/v1/documentos/a-classificar": () => json(200, { total: 0, itens: [], proximo_cursor: null }),
    "GET /api/v1/onvio/:competencia": (_r: Request, { competencia }: Record<string, string>) => json(200, { ...b, competencia }),
    "PUT /api/v1/onvio/:competencia/linhas/:id": async (r: Request, { id }: Record<string, string>) => {
      const { lancado } = (await r.clone().json()) as { lancado: boolean };
      b.linhas = b.linhas.map((l) => (l.vinculo_id === id ? { ...l, lancado: lancado ? { em: "2026-12-14T12:00:00.000Z", por: "Direção Fictícia", mudou: false } : null } : l));
      return json(200, b);
    },
  };
}
