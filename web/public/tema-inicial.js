/*
 * Aplica o tema antes da primeira pintura, sem piscar o tema errado. Espelha src/lib/tema.ts.
 * Fica em arquivo próprio porque a CSP do ZERIS (`script-src 'self'`) não aceita script inline.
 * A escolha fica num cookie (a casca não usa localStorage, D3): "escuro" (padrão), "claro" ou "sistema".
 */
(function () {
  try {
    var m = document.cookie.match(/(?:^|; )zeris-tema=(escuro|claro|sistema)/);
    var pref = m ? m[1] : "escuro";
    var claro = pref === "claro" || (pref === "sistema" && window.matchMedia("(prefers-color-scheme: light)").matches);
    document.documentElement.setAttribute("data-tema", claro ? "claro" : "escuro");
  } catch (e) {
    /* fica o padrão (escuro) */
  }
})();
