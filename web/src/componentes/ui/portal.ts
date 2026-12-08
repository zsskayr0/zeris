/**
 * Onde pendurar balões e listas flutuantes. Um `<dialog>` modal fica na camada de cima do navegador e deixa o resto
 * da página inerte: o que for para o `body` apareceria atrás dele, sem clique. Dentro de um diálogo, vai no diálogo.
 */
export function destinoPortal(ancora: Element | null): Element {
  return ancora?.closest("dialog") ?? document.body;
}

/**
 * Ref do invólucro flutuante. Dentro de um diálogo, o `position: fixed` passaria a contar a partir do diálogo (o
 * `transform` da entrada e o `backdrop-filter` do vidro fazem dele o bloco de contenção) e seria recortado pela borda
 * dele. Como popover, o invólucro sobe para a camada de cima: volta a contar da janela e fica na frente do diálogo,
 * sem deixar de ser filho dele (por isso não fica inerte).
 */
export function subirCamada(el: HTMLElement | null) {
  if (!el?.closest("dialog") || typeof el.showPopover !== "function") return;
  el.popover = "manual";
  if (!el.matches(":popover-open")) el.showPopover();
}
