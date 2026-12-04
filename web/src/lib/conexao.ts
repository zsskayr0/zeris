// Estados de conexão distintos (ZERIS-FRONTEND.md §10; ADR 0014 N1).
import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";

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
    queryKey: ["conexao"],
    queryFn: sondar,
    retry: false,
    refetchInterval: (q) => (q.state.data === "pronto" ? 60_000 : 15_000),
    refetchOnWindowFocus: true,
    networkMode: "always",
  });

  // Guarda quando o servidor começou a falhar, para dizer "fora do ar desde 14:32".
  const desde = useRef<Date | null>(null);
  if (data === "falha_do_servidor") desde.current ??= new Date();
  else desde.current = null;

  return classificar(online, data, desde.current);
}
