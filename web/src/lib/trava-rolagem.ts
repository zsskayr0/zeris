// Trava a rolagem da página enquanto há uma sobreposição modal aberta (diálogos, Configurações, tela cheia). Conta as
// travas, para modais empilhados: só a última a sair libera. Compensa a largura da barra de rolagem para a página não
// dar um pulo quando ela some.
import { useEffect } from "react";

let travas = 0;
let anterior: { overflow: string; paddingRight: string } | null = null;

export function travar(): () => void {
  const html = document.documentElement;
  if (travas === 0) {
    anterior = { overflow: html.style.overflow, paddingRight: html.style.paddingRight };
    const barra = window.innerWidth - html.clientWidth;
    if (barra > 0) html.style.paddingRight = `${barra + (Number.parseFloat(getComputedStyle(html).paddingRight) || 0)}px`;
    html.style.overflow = "hidden";
  }
  travas += 1;
  let solta = false;
  return () => {
    if (solta) return;
    solta = true;
    travas -= 1;
    if (travas === 0 && anterior) {
      html.style.overflow = anterior.overflow;
      html.style.paddingRight = anterior.paddingRight;
      anterior = null;
    }
  };
}

/** Enquanto `ativa`, a página de trás não rola. */
export function useTravaRolagem(ativa: boolean): void {
  useEffect(() => (ativa ? travar() : undefined), [ativa]);
}

/** Quantas travas estão ativas (para os testes). */
export const travasAtivas = () => travas;
