/*
 * Aplica as preferências visuais antes da primeira pintura (sem piscar tema, cor ou fonte errados).
 * Espelha `aplicar` e `doCookie` de src/lib/preferencias.ts. Fica em arquivo próprio porque a CSP do ZERIS
 * (`script-src 'self'`) não aceita script inline. O cookie é só cache: a fonte da verdade é o servidor.
 */
(function () {
  try {
    var m = document.cookie.match(/(?:^|; )zeris-pref=([^;]*)/);
    var c = {};
    (m ? m[1] : "").split(".").forEach(function (par) {
      var i = par.indexOf("=");
      if (i > 0) c[par.slice(0, i)] = par.slice(i + 1);
    });
    var um = function (v, lista, padrao) {
      return lista.indexOf(v) >= 0 ? v : padrao;
    };
    var midia = function (q) {
      return window.matchMedia(q).matches;
    };
    var h = document.documentElement;
    var tema = um(c.t, ["escuro", "claro", "sistema"], "escuro");
    var mov = um(c.v, ["sistema", "completo", "reduzido"], "sistema");
    var transp = um(c.r, ["completa", "reduzida"], "completa");
    var matiz = /^\d{1,3}$/.test(c.m || "") && Number(c.m) <= 359 ? c.m : "184";
    h.setAttribute("data-tema", tema === "claro" || (tema === "sistema" && midia("(prefers-color-scheme: light)")) ? "claro" : "escuro");
    h.setAttribute("data-movimento", mov === "reduzido" || (mov === "sistema" && midia("(prefers-reduced-motion: reduce)")) ? "reduzido" : "completo");
    // D27: só o perfil reduz a transparência; o pedido do sistema não desliga o vidro.
    h.setAttribute("data-transparencia", transp === "reduzida" ? "reduzida" : "completa");
    h.setAttribute("data-fonte", um(c.f, ["padrao", "sistema", "geist", "jakarta", "figtree", "plex", "legivel"], "padrao"));
    h.setAttribute("data-tamanho", um(c.s, ["pequeno", "normal", "grande", "maior"], "normal"));
    h.setAttribute("data-densidade", um(c.d, ["confortavel", "compacta"], "confortavel"));
    h.style.setProperty("--matiz", matiz);
  } catch (e) {
    /* ficam os padrões do index.html */
  }
})();
