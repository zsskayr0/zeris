import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect } from "react";
import { aplicar, gravarCache, lerCache, type Preferencias } from "@/lib/preferencias";

export const CHAVE_PREFERENCIAS = ["eu", "preferencias"] as const;

/**
 * Preferências do perfil. Começam do cache (cookie) para não piscar; `mudar` aplica na hora, grava o cache e
 * (quando o servidor tiver a rota) sincroniza com o perfil, que é a fonte da verdade.
 */
export function usePreferencias() {
  const queryClient = useQueryClient();
  const { data } = useQuery({
    queryKey: CHAVE_PREFERENCIAS,
    queryFn: () => lerCache(),
    initialData: () => lerCache(),
    staleTime: Number.POSITIVE_INFINITY,
  });
  const preferencias = data;

  const mudar = useCallback(
    (parcial: Partial<Preferencias>) => {
      const atual = queryClient.getQueryData<Preferencias>(CHAVE_PREFERENCIAS) ?? lerCache();
      const nova = { ...atual, ...parcial };
      queryClient.setQueryData(CHAVE_PREFERENCIAS, nova);
      gravarCache(nova);
      aplicar(nova);
    },
    [queryClient],
  );

  return { preferencias, mudar };
}

/** Reaplica quando o aparelho troca tema, movimento ou transparência (para quem escolheu "sistema"). */
export function useAcompanharAparelho(preferencias: Preferencias) {
  useEffect(() => {
    aplicar(preferencias);
    const consultas = ["(prefers-color-scheme: light)", "(prefers-reduced-motion: reduce)", "(prefers-reduced-transparency: reduce)"];
    const listas = consultas.map((q) => globalThis.matchMedia?.(q)).filter((m): m is MediaQueryList => !!m);
    const reaplicar = () => aplicar(preferencias);
    for (const m of listas) m.addEventListener("change", reaplicar);
    return () => {
      for (const m of listas) m.removeEventListener("change", reaplicar);
    };
  }, [preferencias]);
}
