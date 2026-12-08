// Arquivos recebidos pelo Compartilhar → ZERIS (Web Share Target). O service worker (pwa/sw.js) os guarda num cache à
// parte até a tela de captura pegá-los; a tela apaga depois do envio ou do descarte. São arquivos do próprio aparelho,
// nunca dados da API (ADR 0014). Nada aqui vai para a rede.

export const CACHE_COMPARTILHADO = "zeris-compartilhado";

/** Id que o service worker gera (`<tempo>-<aleatório>`); qualquer outra coisa na URL é ignorada. */
export const idValido = (id: string | undefined): id is string => !!id && /^[a-z0-9]{1,16}-[a-z0-9]{1,16}$/.test(id);

const doId = (id: string) => (r: Request) => new URL(r.url).pathname.startsWith(`/compartilhado/${id}/`);
const ordem = (r: Request) => Number(new URL(r.url).pathname.split("/").at(-1));

/** Os arquivos de um compartilhamento, na ordem em que vieram. Sem cache (navegador antigo) ou id inválido: nenhum. */
export async function lerCompartilhado(id: string | undefined): Promise<File[]> {
  if (!idValido(id) || !("caches" in globalThis)) return [];
  const cache = await caches.open(CACHE_COMPARTILHADO);
  const pedidos = (await cache.keys()).filter(doId(id)).sort((a, b) => ordem(a) - ordem(b));
  const arquivos: File[] = [];
  for (const p of pedidos) {
    const r = await cache.match(p);
    if (!r) continue;
    const tipo = r.headers.get("content-type") ?? "application/octet-stream";
    const nome = decodeURIComponent(r.headers.get("x-zeris-nome") ?? `arquivo-${ordem(p) + 1}`);
    arquivos.push(new File([await r.blob()], nome, { type: tipo }));
  }
  return arquivos;
}

/** Apaga o compartilhamento do aparelho (depois do envio ou do descarte). */
export async function apagarCompartilhado(id: string | undefined): Promise<void> {
  if (!idValido(id) || !("caches" in globalThis)) return;
  const cache = await caches.open(CACHE_COMPARTILHADO);
  await Promise.all((await cache.keys()).filter(doId(id)).map((p) => cache.delete(p)));
}
