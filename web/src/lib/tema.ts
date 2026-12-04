// Tema da interface (D25): escuro por padrão, claro opcional, ou igual ao aparelho.
// A escolha fica num cookie, não no armazenamento local do navegador (a casca não guarda dados, D3);
// `public/tema-inicial.js` lê o mesmo cookie antes da primeira pintura.

export type PreferenciaTema = "escuro" | "claro" | "sistema";
const COOKIE = "zeris-tema";
const UM_ANO = 365 * 24 * 60 * 60;

export function lerPreferencia(): PreferenciaTema {
  const m = document.cookie.match(/(?:^|; )zeris-tema=(escuro|claro|sistema)/);
  return (m?.[1] as PreferenciaTema | undefined) ?? "escuro";
}

function sistemaClaro(): boolean {
  return globalThis.matchMedia?.("(prefers-color-scheme: light)").matches === true;
}

export function aplicarTema(p: PreferenciaTema = lerPreferencia()) {
  const claro = p === "claro" || (p === "sistema" && sistemaClaro());
  document.documentElement.dataset.tema = claro ? "claro" : "escuro";
}

export function salvarTema(p: PreferenciaTema) {
  const seguro = globalThis.location?.protocol === "https:" ? "; Secure" : "";
  document.cookie = `${COOKIE}=${p}; Path=/; Max-Age=${UM_ANO}; SameSite=Lax${seguro}`;
  aplicarTema(p);
}

/** Com "igual ao aparelho", acompanha a troca de tema do sistema sem recarregar. */
export function acompanharSistema() {
  globalThis.matchMedia?.("(prefers-color-scheme: light)").addEventListener("change", () => {
    if (lerPreferencia() === "sistema") aplicarTema("sistema");
  });
}
