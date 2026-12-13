import { type RefObject, useLayoutEffect, useState } from "react";

export type Lado = "direita" | "abaixo-fim" | "abaixo-inicio" | "acima" | "acima-fim";

/**
 * Posição fixa (na janela) de um balão ao lado do elemento âncora. Renderizado num portal: o vidro
 * (`backdrop-filter`) cria um bloco de contenção e prenderia um `position: fixed` dentro da barra lateral.
 */
export function usePosicao(ancora: RefObject<HTMLElement | null>, aberto: boolean, lado: Lado, distancia = 8) {
  const [pos, setPos] = useState<{ top: number; left: number; origem: string } | null>(null);
  useLayoutEffect(() => {
    if (!aberto) return;
    const calcular = () => {
      const r = ancora.current?.getBoundingClientRect();
      if (!r) return;
      if (lado === "direita") setPos({ top: r.top + r.height / 2, left: r.right + distancia, origem: "left center" });
      else if (lado === "acima") setPos({ top: r.top - distancia, left: r.left + r.width / 2, origem: "bottom center" });
      else if (lado === "acima-fim") setPos({ top: r.top - distancia, left: r.right, origem: "bottom right" });
      else if (lado === "abaixo-inicio") setPos({ top: r.bottom + distancia, left: r.left, origem: "top left" });
      else setPos({ top: r.bottom + distancia, left: r.right, origem: "top right" });
    };
    calcular();
    window.addEventListener("resize", calcular);
    window.addEventListener("scroll", calcular, true);
    return () => {
      window.removeEventListener("resize", calcular);
      window.removeEventListener("scroll", calcular, true);
    };
  }, [ancora, aberto, lado, distancia]);
  return pos;
}

/** Deslocamento do balão em relação ao ponto calculado (o ponto é a borda do lado escolhido). */
export const TRANSLADO: Record<Lado, string> = {
  direita: "translateY(-50%)",
  acima: "translate(-50%, -100%)",
  "acima-fim": "translate(-100%, -100%)",
  "abaixo-inicio": "none",
  "abaixo-fim": "translateX(-100%)",
};
