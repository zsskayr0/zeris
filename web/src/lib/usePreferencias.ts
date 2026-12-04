import { type QueryClient, useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect } from "react";
import { api, chamar, type UsuarioSessao } from "@/api/cliente";
import { chaves } from "@/api/consultas";
import { useAvisar } from "@/componentes/ui/avisos";
import { aplicar, gravarCache, lerCache, normalizar, type Preferencias } from "@/lib/preferencias";

export const CHAVE_PREFERENCIAS = ["eu", "preferencias"] as const;

/** Espera entre a última mudança e o envio ao servidor (a régua de matiz muda dezenas de vezes por segundo). */
export const ESPERA_ENVIO = 400;

/** Mudanças ainda não enviadas, por cliente de consulta (todas as instâncias do hook compartilham). */
type Envio = { parcial: Partial<Preferencias>; relogio: ReturnType<typeof setTimeout> | null; emVoo: number };
const envios = new WeakMap<QueryClient, Envio>();
function envioDe(qc: QueryClient): Envio {
  let e = envios.get(qc);
  if (!e) envios.set(qc, (e = { parcial: {}, relogio: null, emVoo: 0 }));
  return e;
}
function pendente(qc: QueryClient): boolean {
  const e = envioDe(qc);
  return e.relogio !== null || e.emVoo > 0;
}

function guardar(qc: QueryClient, p: Preferencias) {
  qc.setQueryData(CHAVE_PREFERENCIAS, p);
  gravarCache(p);
  aplicar(p);
}

/**
 * Preferências do perfil (D26). A fonte da verdade é o servidor (`/eu` traz as preferências; `PATCH
 * /eu/preferencias` grava); o cookie é só o cache da primeira pintura. `mudar` aplica na hora e envia em lote,
 * depois de uma pausa curta.
 */
export function usePreferencias() {
  const queryClient = useQueryClient();
  const avisar = useAvisar();
  const { data } = useQuery({
    queryKey: CHAVE_PREFERENCIAS,
    queryFn: () => lerCache(),
    initialData: () => lerCache(),
    staleTime: Number.POSITIVE_INFINITY,
  });

  const enviar = useCallback(async () => {
    const e = envioDe(queryClient);
    const corpo = e.parcial;
    e.parcial = {};
    e.relogio = null;
    e.emVoo++;
    try {
      const salvas = normalizar(await chamar(api.PATCH("/api/v1/eu/preferencias", { body: corpo })));
      queryClient.setQueryData<UsuarioSessao | null>(chaves.eu, (eu) => (eu ? { ...eu, preferencias: salvas } : eu));
      // Só assume a resposta se nada mudou enquanto ela vinha (senão a tela voltaria atrás por um instante).
      if (e.emVoo === 1 && e.relogio === null) guardar(queryClient, salvas);
    } catch {
      avisar("Não foi possível guardar a aparência no seu perfil. Ela vale só neste aparelho por enquanto.", "perigo");
    } finally {
      e.emVoo--;
    }
  }, [queryClient, avisar]);

  const mudar = useCallback(
    (parcial: Partial<Preferencias>) => {
      const atual = queryClient.getQueryData<Preferencias>(CHAVE_PREFERENCIAS) ?? lerCache();
      guardar(queryClient, { ...atual, ...parcial });
      if (!queryClient.getQueryData<UsuarioSessao | null>(chaves.eu)) return; // sem sessão: só o aparelho
      const e = envioDe(queryClient);
      e.parcial = { ...e.parcial, ...parcial };
      if (e.relogio) clearTimeout(e.relogio);
      e.relogio = setTimeout(() => void enviar(), ESPERA_ENVIO);
    },
    [queryClient, enviar],
  );

  return { preferencias: data, mudar };
}

/**
 * Adota as preferências que vêm com a sessão (`GET /eu`, ou a resposta do login): ao entrar, ao voltar à aba e
 * quando outro aparelho mudou algo. Escuta o cache direto: o login limpa o cache (`clear`), e um `useQuery` da
 * raiz, que não volta a renderizar, ficaria preso à consulta antiga. Não atropela uma mudança que ainda está
 * indo para o servidor.
 */
export function useSincronizarPreferencias() {
  const queryClient = useQueryClient();
  useEffect(() => {
    const adotar = () => {
      const doServidor = queryClient.getQueryData<UsuarioSessao | null>(chaves.eu)?.preferencias;
      if (!doServidor || pendente(queryClient)) return;
      const p = normalizar(doServidor);
      const atual = queryClient.getQueryData<Preferencias>(CHAVE_PREFERENCIAS);
      if (JSON.stringify(atual) !== JSON.stringify(p)) guardar(queryClient, p);
    };
    adotar();
    return queryClient.getQueryCache().subscribe((evento) => {
      const chave = evento.query.queryKey;
      if (evento.type === "updated" && chave.length === 1 && chave[0] === chaves.eu[0]) adotar();
    });
  }, [queryClient]);
}

/** Reaplica quando o aparelho troca tema, movimento ou transparência (para quem escolheu "sistema"). */
export function useAcompanharAparelho(preferencias: Preferencias) {
  const queryClient = useQueryClient();
  useEffect(() => {
    aplicar(preferencias);
    const consultas = ["(prefers-color-scheme: light)", "(prefers-reduced-motion: reduce)", "(prefers-reduced-transparency: reduce)"];
    const listas = consultas.map((q) => globalThis.matchMedia?.(q)).filter((m): m is MediaQueryList => !!m);
    // Lê o valor do cache na hora (o da renderização pode estar velho, ver acima).
    const reaplicar = () => aplicar(queryClient.getQueryData<Preferencias>(CHAVE_PREFERENCIAS) ?? preferencias);
    for (const m of listas) m.addEventListener("change", reaplicar);
    return () => {
      for (const m of listas) m.removeEventListener("change", reaplicar);
    };
  }, [preferencias, queryClient]);
}
