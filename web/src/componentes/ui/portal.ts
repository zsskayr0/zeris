/**
 * Onde pendurar balões e listas flutuantes. Um `<dialog>` modal fica na camada de cima do navegador e deixa o resto
 * da página inerte: o que for para o `body` apareceria atrás dele, sem clique. Dentro de um diálogo, vai no diálogo.
 */
export function destinoPortal(ancora: Element | null): Element {
  return ancora?.closest("dialog") ?? document.body;
}
