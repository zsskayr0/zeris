// Estados de conexão distintos (ZERIS-FRONTEND.md §10; ADR 0014 N1).
//
// Como cada um aparece em produção (ADR 0011: o ZERIS escuta em 127.0.0.1 e o `tailscale serve` publica o HTTPS):
// - sem internet: o próprio aparelho diz que está desconectado (`navigator.onLine`);
// - inacessível: o pedido nem chega (Tailscale desligado no aparelho, ou a máquina do servidor fora da rede);
// - fora do ar: alguém responde, mas não o ZERIS pronto (o `tailscale serve` devolve 502 com o processo parado;
//   o próprio ZERIS devolve 503 sem banco ou disco).
import { useQuery } from "@tanstack/react-query";
import { useEffect, useState, useSyncExternalStore } from "react";

export type Conexao =
  | { tipo: "ok" }
  | { tipo: "sem_internet" }
  | { tipo: "inacessivel" }
  | { tipo: "fora_do_ar"; desde: Date };

/** Resultado de uma sondagem de `/health/ready`. */
export type Sondagem = "pronto" | "falha_do_servidor" | "sem_resposta";

export async function sondar(): Promise<Sondagem> {
  try {
    const r = await globalThis.fetch("/health/ready", { cache: "no-store" });
    return r.ok ? "pronto" : "falha_do_servidor";
  } catch {
    return "sem_resposta";
  }
}

/** Regra pura: combina o estado do aparelho com a última sondagem. */
export function classificar(online: boolean, sondagem: Sondagem | undefined, desde: Date | null): Conexao {
  if (!online) return { tipo: "sem_internet" };
  if (sondagem === "sem_resposta") return { tipo: "inacessivel" };
  if (sondagem === "falha_do_servidor") return { tipo: "fora_do_ar", desde: desde ?? new Date() };
  return { tipo: "ok" };
}

// Quando o servidor começou a falhar, para dizer "fora do ar desde 14:32". Um só para a página inteira: a faixa e a
// tela de conexão mostram a mesma hora. Só na memória; nada fica guardado no aparelho.
let inicioDaFalha: Date | null = null;

/** Sonda e anota o começo da falha (a primeira sondagem que falhou depois de uma que deu certo). */
async function sondarAnotando(): Promise<Sondagem> {
  const s = await sondar();
  if (s === "falha_do_servidor") inicioDaFalha ??= new Date();
  else if (s === "pronto") inicioDaFalha = null;
  return s;
}

/** Só para os testes: esquece a hora da falha anterior. */
export function esquecerFalha() {
  inicioDaFalha = null;
}

export const chaveConexao = ["conexao"] as const;

export function useConexao(): Conexao {
  const [online, setOnline] = useState(() => globalThis.navigator?.onLine ?? true);
  useEffect(() => {
    const ligar = () => setOnline(true);
    const desligar = () => setOnline(false);
    window.addEventListener("online", ligar);
    window.addEventListener("offline", desligar);
    return () => {
      window.removeEventListener("online", ligar);
      window.removeEventListener("offline", desligar);
    };
  }, []);

  const { data } = useQuery({
    queryKey: chaveConexao,
    queryFn: sondarAnotando,
    retry: false,
    refetchInterval: (q) => (q.state.data === "pronto" ? 60_000 : 15_000),
    refetchOnWindowFocus: true,
    refetchOnReconnect: true,
    // A sondagem roda mesmo "sem internet": é ela que descobre a volta.
    networkMode: "always",
  });

  return classificar(online, data, inicioDaFalha);
}

// Tela cheia de conexão (abrir o app sem servidor): enquanto ela aparece, a faixa do topo não repete a mensagem.
let telasCheias = 0;
const ouvintes = new Set<() => void>();
const avisarOuvintes = () => ouvintes.forEach((f) => f());

/** A tela cheia se anuncia enquanto está montada. */
export function useAnunciarTelaCheia() {
  useEffect(() => {
    telasCheias++;
    avisarOuvintes();
    return () => {
      telasCheias--;
      avisarOuvintes();
    };
  }, []);
}

/** A faixa pergunta se há uma tela cheia de conexão aberta. */
export function useHaTelaCheia(): boolean {
  return useSyncExternalStore(
    (f) => {
      ouvintes.add(f);
      return () => ouvintes.delete(f);
    },
    () => telasCheias > 0,
    () => false,
  );
}
