/*
 * Service worker do ZERIS: guarda SÓ a casca (ADR 0009, ADR 0014 N1, D3).
 *
 * - A casca (index.html, JS, CSS, fontes, ícones) fica em cache para o app abrir sem rede e explicar o motivo.
 * - Nada da API (`/api/`) nem da saúde (`/health`) passa por aqui: sem cache, sem dado velho no aparelho.
 * - Navegação: rede primeiro. Sem rede, ou com o servidor fora do ar (o `tailscale serve` responde 502), abre a
 *   casca guardada, e a própria casca mostra o estado da conexão.
 *
 * O build (vite.config.ts, plugin `casca`) troca __VERSAO__ e __ARQUIVOS__ pela lista do que foi gerado.
 */
const VERSAO = "__VERSAO__";
const ARQUIVOS = __ARQUIVOS__;
const CACHE = `zeris-casca-${VERSAO}`;

/** O que nunca é guardado nem servido do cache. */
function foraDaCasca(url) {
  return url.origin !== self.location.origin || url.pathname.startsWith("/api/") || url.pathname === "/api" || url.pathname.startsWith("/health");
}

self.addEventListener("install", (evento) => {
  evento.waitUntil(
    caches
      .open(CACHE)
      .then((c) => c.addAll(ARQUIVOS))
      .then(() => self.skipWaiting()),
  );
});

self.addEventListener("activate", (evento) => {
  evento.waitUntil(
    caches
      .keys()
      .then((nomes) => Promise.all(nomes.filter((n) => n.startsWith("zeris-casca-") && n !== CACHE).map((n) => caches.delete(n))))
      .then(() => self.clients.claim()),
  );
});

async function navegar(pedido) {
  try {
    const resposta = await fetch(pedido);
    // 5xx: o proxy respondeu, mas o ZERIS não. A casca explica melhor que a página de erro do proxy.
    if (resposta.status < 500) return resposta;
  } catch {
    /* sem rede ou servidor inacessível: cai na casca */
  }
  const casca = await caches.match("/index.html", { cacheName: CACHE });
  return casca ?? Response.error();
}

async function daCasca(pedido) {
  const guardado = await caches.match(pedido, { cacheName: CACHE });
  return guardado ?? fetch(pedido);
}

self.addEventListener("fetch", (evento) => {
  const pedido = evento.request;
  if (pedido.method !== "GET") return;
  const url = new URL(pedido.url);
  if (foraDaCasca(url)) return;
  if (pedido.mode === "navigate") {
    evento.respondWith(navegar(pedido));
    return;
  }
  if (ARQUIVOS.includes(url.pathname)) evento.respondWith(daCasca(pedido));
});
