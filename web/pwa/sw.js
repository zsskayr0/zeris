/*
 * Service worker do ZERIS: guarda SÓ a casca (ADR 0009, ADR 0014 N1, D3).
 *
 * - A casca (index.html, JS, CSS, fontes, ícones) fica em cache para o app abrir sem rede e explicar o motivo.
 * - Nada da API (`/api/`) nem da saúde (`/health`) passa por aqui: sem cache, sem dado velho no aparelho.
 * - Navegação: rede primeiro. Sem rede, ou com o servidor fora do ar (o `tailscale serve` responde 502), abre a
 *   casca guardada, e a própria casca mostra o estado da conexão.
 *
 * - Compartilhar → ZERIS (Web Share Target, F1 fatia 3): o `POST /compartilhar` traz os arquivos. Eles ficam num
 *   cache à parte só até a tela de captura pegá-los; ela apaga depois do envio ou do descarte, e o que passar de 24 h
 *   é varrido aqui. São arquivos do próprio aparelho, nunca dados da API.
 *
 * O build (vite.config.ts, plugin `casca`) troca __VERSAO__ e __ARQUIVOS__ pela lista do que foi gerado.
 */
const VERSAO = "__VERSAO__";
const ARQUIVOS = __ARQUIVOS__;
const CACHE = `zeris-casca-${VERSAO}`;
const COMPARTILHADO = "zeris-compartilhado";
const VALIDADE_COMPARTILHADO = 24 * 60 * 60 * 1000;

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
      .then(() => caches.open(COMPARTILHADO))
      .then(varrerCompartilhados)
      .then(() => self.clients.claim()),
  );
});

/** Apaga o que foi compartilhado há mais de 24 h e nunca foi enviado nem descartado. */
async function varrerCompartilhados(cache) {
  const agora = Date.now();
  for (const pedido of await cache.keys()) {
    const r = await cache.match(pedido);
    const quando = Number(r?.headers.get("x-zeris-quando") ?? 0);
    if (!(agora - quando < VALIDADE_COMPARTILHADO)) await cache.delete(pedido);
  }
}

/** Web Share Target: guarda os arquivos e leva à tela de captura, que os pega pelo id. */
async function receberCompartilhado(pedido) {
  const destino = (q) => Response.redirect(new URL(`/capturar?compartilhado=${q}`, self.location.origin).href, 303);
  let arquivos = [];
  try {
    const dados = await pedido.formData();
    arquivos = dados.getAll("arquivos").filter((f) => typeof f !== "string" && f.size > 0);
  } catch {
    /* corpo ilegível: a tela diz que nada chegou */
  }
  if (arquivos.length === 0) return destino("vazio");
  const id = `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
  const cache = await caches.open(COMPARTILHADO);
  await varrerCompartilhados(cache);
  const quando = String(Date.now());
  await Promise.all(
    arquivos.map((f, i) =>
      cache.put(
        new URL(`/compartilhado/${id}/${i}`, self.location.origin).href,
        new Response(f, {
          headers: { "content-type": f.type || "application/octet-stream", "x-zeris-nome": encodeURIComponent(f.name || `arquivo-${i + 1}`), "x-zeris-quando": quando },
        }),
      ),
    ),
  );
  return destino(id);
}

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
  const url = new URL(pedido.url);
  if (pedido.method === "POST" && url.origin === self.location.origin && url.pathname === "/compartilhar") {
    evento.respondWith(receberCompartilhado(pedido));
    return;
  }
  if (pedido.method !== "GET") return;
  if (foraDaCasca(url)) return;
  if (pedido.mode === "navigate") {
    evento.respondWith(navegar(pedido));
    return;
  }
  if (ARQUIVOS.includes(url.pathname)) evento.respondWith(daCasca(pedido));
});
