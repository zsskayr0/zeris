// Calendário da escala e troca de plantão (F2, fatia 2).
// PROVISÓRIO: o contrato do Backend ainda não existe. Os tipos abaixo são a proposta do Frontend (nota
// frontend-f2-fatia2-contrato-proposto.md) e somem quando o contrato sair: aí as chamadas passam a `api.*` com os tipos
// gerados (CLAUDE.md: "nunca escreva tipos de API à mão"). Quem trabalha é regra do servidor: a tela só mostra.
import { queryOptions } from "@tanstack/react-query";
import { ErroApi, ErroDeRede } from "@/api/cliente";

export type MotivoSaida = "falta" | "atestado" | "afastamento" | "ferias" | "troca" | "ausencia";
export type Saida = { pessoa_id: string; motivo: MotivoSaida; rotulo: string; ocorrencia_id: string | null; ate: string | null };
export type Entrada = { pessoa_id: string | null; nome: string; externo: boolean; motivo: "extra" | "troca"; cobre: string | null; ocorrencia_id: string | null };
export type EquipeRef = { id: string; codigo: string; nome: string | null; turno: "D" | "N"; hora_inicio: string; hora_fim: string };
export type PlantaoCalendario = {
  dia: string;
  inicio: string;
  fim: string;
  paridade: "par" | "impar";
  lider: string | null;
  /** Escala-base do dia, sem as exceções (a líder incluída). */
  escalados: string[];
  saidas: Saida[];
  entradas: Entrada[];
  feriado_trabalhado: boolean;
  avisos: string[];
};
export type EquipeCalendario = { equipe: EquipeRef; membros: string[]; plantoes: PlantaoCalendario[] };
export type PessoaCalendario = {
  pessoa_id: string;
  nome: string;
  apelido: string | null;
  matricula: number | null;
  externo: boolean;
  telefone: string | null;
};
export type CalendarioEscala = { mes: string; dias: Array<{ dia: string; feriado: string | null }>; pessoas: PessoaCalendario[]; equipes: EquipeCalendario[] };
export type PedidoTroca = { pessoa_a: string; dia_x: string; pessoa_b: string; dia_y: string | null; observacao: string | null };
export type PernaTroca = { dia: string; equipe: EquipeRef; inicio: string; fim: string; sai: string; entra: string; ocorrencia_id: string | null };
export type TrocaVista = { id: string | null; pernas: PernaTroca[]; avisos: string[] };

async function pedir<T>(metodo: string, caminho: string, corpo?: unknown, cabecalhos: Record<string, string> = {}): Promise<T> {
  let r: Response;
  try {
    r = await globalThis.fetch(
      new Request(`${globalThis.location?.origin ?? ""}${caminho}`, {
        method: metodo,
        credentials: "same-origin",
        headers: corpo === undefined ? cabecalhos : { "Content-Type": "application/json", ...cabecalhos },
        body: corpo === undefined ? undefined : JSON.stringify(corpo),
      }),
    );
  } catch {
    throw new ErroDeRede();
  }
  const dados = (await r.json().catch(() => null)) as (T & { erro?: string; mensagem?: string }) | null;
  if (!r.ok) throw new ErroApi(r.status, dados?.erro ?? "desconhecido", dados?.mensagem ?? `O servidor respondeu ${r.status}.`, dados);
  return dados as T;
}

export type FiltroCalendario = { mes: string; equipe?: string | undefined; pessoa?: string | undefined };

export const chavesCalendario = { todos: ["escala", "calendario"] as const, mes: (f: FiltroCalendario) => ["escala", "calendario", f] as const };

export const consultaCalendario = (f: FiltroCalendario) =>
  queryOptions({
    queryKey: chavesCalendario.mes(f),
    queryFn: () => {
      const q = new URLSearchParams({ mes: f.mes });
      if (f.equipe) q.set("equipe", f.equipe);
      if (f.pessoa) q.set("pessoa", f.pessoa);
      return pedir<CalendarioEscala>("GET", `/api/v1/escala/calendario?${q}`);
    },
  });

/** Prévia da troca: as pernas e os avisos, sem gravar. Avisos nunca bloqueiam; 422 diz o que impede. */
export const simularTroca = (p: PedidoTroca) => pedir<TrocaVista>("POST", "/api/v1/trocas?simular=true", p);
export const registrarTroca = (p: PedidoTroca, chave: string) => pedir<TrocaVista>("POST", "/api/v1/trocas", p, { "Idempotency-Key": chave });
