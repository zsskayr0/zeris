// @vitest-environment node
// O service worker da casca (pwa/sw.js): guarda só a casca e nunca a API (ADR 0009, ADR 0014 N1, D3).
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { describe, expect, it, vi } from "vitest";
import { montarSw } from "../pwa/montar.js";

const ORIGEM = "https://zeris.exemplo.ts.net";
const ARQUIVOS = ["/index.html", "/assets/app-abc123.js", "/assets/app-abc123.css", "/icones/icone-192.png"];

type Pedido = { method: string; url: string; mode: string; formData?: () => Promise<FormData> };
type Evento = { request?: Pedido; waitUntil?: (p: Promise<unknown>) => void; respondWith?: (p: Promise<Response>) => void };

/** Carrega o modelo como o build faz (versão e lista trocadas) num `self` falso, com cache e rede falsos. */
function carregar(rede: (p: Pedido) => Promise<Response>) {
  const modelo = readFileSync(fileURLToPath(new URL("../pwa/sw.js", import.meta.url)), "utf8");
  const fonte = montarSw(modelo, "v2", ARQUIVOS);

  const ouvintes = new Map<string, (e: Evento) => void>();
  const armazenados = new Map<string, Map<string, string | Response>>([
    ["zeris-casca-v1", new Map([["/index.html", "casca antiga"]])],
    ["outro-cache", new Map()],
  ]);
  const caminho = (p: Pedido | { url: string } | string) =>
    typeof p === "string" ? (p.startsWith("http") ? new URL(p).pathname : p) : new URL(p.url).pathname;
  const resposta = (v: string | Response | undefined) => (v === undefined ? undefined : typeof v === "string" ? new Response(v) : v.clone());
  const caches = {
    open: async (nome: string) => {
      const c = armazenados.get(nome) ?? new Map<string, string | Response>();
      armazenados.set(nome, c);
      return {
        addAll: async (urls: string[]) => urls.forEach((u) => c.set(u, `casca:${u}`)),
        put: async (u: string, r: Response) => void c.set(caminho(u), r),
        keys: async () => [...c.keys()].map((k) => ({ url: `${ORIGEM}${k}` })),
        match: async (p: { url: string } | string) => resposta(c.get(caminho(p))),
        delete: async (p: { url: string } | string) => c.delete(caminho(p)),
      };
    },
    keys: async () => [...armazenados.keys()],
    delete: async (nome: string) => armazenados.delete(nome),
    match: async (p: Pedido | string, o: { cacheName: string }) => {
      return resposta(armazenados.get(o.cacheName)?.get(caminho(p)));
    },
  };
  const self = {
    location: new URL(`${ORIGEM}/sw.js`),
    addEventListener: (tipo: string, f: (e: Evento) => void) => ouvintes.set(tipo, f),
    skipWaiting: vi.fn(async () => undefined),
    clients: { claim: vi.fn(async () => undefined) },
  };
  const fetch = vi.fn(rede);
  new Function("self", "caches", "fetch", fonte)(self, caches, fetch);

  async function ciclo(tipo: "install" | "activate") {
    let espera: Promise<unknown> = Promise.resolve();
    ouvintes.get(tipo)?.({ waitUntil: (p) => (espera = p) });
    await espera;
  }
  /** Dispara um `fetch` e devolve a resposta do worker, ou `null` se ele deixou o pedido seguir direto. */
  async function pedir(caminhoOuUrl: string, { method = "GET", mode = "cors", corpo }: { method?: string; mode?: string; corpo?: FormData } = {}) {
    let devolvida = null as Promise<Response> | null;
    const url = caminhoOuUrl.startsWith("http") ? caminhoOuUrl : `${ORIGEM}${caminhoOuUrl}`;
    const request: Pedido = { method, url, mode, ...(corpo ? { formData: async () => corpo } : {}) };
    ouvintes.get("fetch")?.({ request, respondWith: (p) => (devolvida = p) });
    return devolvida ? await devolvida : null;
  }
  return { armazenados, self, fetch, ciclo, pedir };
}

const texto = (r: Response | null) => r?.text();

describe("service worker da casca", () => {
  it("o build troca só as linhas marcadas do modelo, e recusa um modelo fora do formato", () => {
    const modelo = readFileSync(fileURLToPath(new URL("../pwa/sw.js", import.meta.url)), "utf8");
    const pronto = montarSw(modelo, "v2", ARQUIVOS);
    expect(pronto).toContain('const VERSAO = "v2";');
    expect(pronto).toContain(`const ARQUIVOS = ${JSON.stringify(ARQUIVOS)};`);
    expect(pronto).not.toMatch(/const (VERSAO|ARQUIVOS) = .*__/);
    expect(() => montarSw("const ARQUIVOS = __ARQUIVOS__;", "v2", [])).toThrow(/VERSAO/);
  });

  it("instala guardando só a casca e, ao ativar, apaga a casca antiga sem mexer em outros caches", async () => {
    const sw = carregar(async () => new Response("rede"));
    await sw.ciclo("install");
    expect([...(sw.armazenados.get("zeris-casca-v2")?.keys() ?? [])]).toEqual(ARQUIVOS);
    expect(sw.self.skipWaiting).toHaveBeenCalled();
    await sw.ciclo("activate");
    expect([...sw.armazenados.keys()].sort()).toEqual(["outro-cache", "zeris-casca-v2", "zeris-compartilhado"]);
    expect(sw.self.clients.claim).toHaveBeenCalled();
  });

  it("não toca na API, na saúde, em outra origem nem em pedidos que mudam algo", async () => {
    const sw = carregar(async () => new Response("rede"));
    await sw.ciclo("install");
    for (const c of ["/api/v1/eu", "/api/v1/pessoas?busca=x", "/api", "/health/ready", "/health/live"]) {
      expect(await sw.pedir(c), c).toBeNull();
      expect(await sw.pedir(c, { mode: "navigate" }), `${c} (navegação)`).toBeNull();
    }
    expect(await sw.pedir("https://outro.exemplo/icones/icone-192.png")).toBeNull();
    expect(await sw.pedir("/index.html", { method: "POST" })).toBeNull();
    expect(sw.fetch).not.toHaveBeenCalled();
  });

  it("navegação vai primeiro à rede; sem rede ou com o proxy em 5xx, abre a casca guardada", async () => {
    let rede: () => Promise<Response> = async () => new Response("página nova", { status: 200 });
    const sw = carregar(() => rede());
    await sw.ciclo("install");
    expect(await texto(await sw.pedir("/pessoas", { mode: "navigate" }))).toBe("página nova");

    rede = async () => new Response("Bad Gateway", { status: 502 });
    expect(await texto(await sw.pedir("/pessoas", { mode: "navigate" }))).toBe("casca:/index.html");

    rede = async () => {
      throw new TypeError("Failed to fetch");
    };
    expect(await texto(await sw.pedir("/agora", { mode: "navigate" }))).toBe("casca:/index.html");

    rede = async () => new Response("não achei", { status: 404 });
    expect((await sw.pedir("/x", { mode: "navigate" }))?.status).toBe(404);
  });

  it("arquivos da casca saem do cache; o que não é da casca segue para a rede", async () => {
    const sw = carregar(async () => new Response("rede"));
    await sw.ciclo("install");
    expect(await texto(await sw.pedir("/assets/app-abc123.js"))).toBe("casca:/assets/app-abc123.js");
    expect(await sw.pedir("/assets/outro-999.js")).toBeNull();
    expect(sw.fetch).not.toHaveBeenCalled();
  });

  it("compartilhar → ZERIS: guarda os arquivos à parte, sem rede, e leva à captura pelo id", async () => {
    const sw = carregar(async () => new Response("rede"));
    await sw.ciclo("install");
    const corpo = new FormData();
    corpo.append("titulo", "Atestado");
    corpo.append("arquivos", new File(["foto 1"], "IMG_0001.jpg", { type: "image/jpeg" }));
    corpo.append("arquivos", new File(["foto 2"], "página 2.png", { type: "image/png" }));
    const r = await sw.pedir("/compartilhar", { method: "POST", mode: "navigate", corpo });
    expect(r?.status).toBe(303);
    const destino = new URL(r!.headers.get("location")!);
    expect(destino.pathname).toBe("/capturar");
    const id = destino.searchParams.get("compartilhado")!;
    expect(id).toMatch(/^[a-z0-9]+-[a-z0-9]+$/);
    const guardados = sw.armazenados.get("zeris-compartilhado")!;
    expect([...guardados.keys()]).toEqual([`/compartilhado/${id}/0`, `/compartilhado/${id}/1`]);
    const segundo = guardados.get(`/compartilhado/${id}/1`) as Response;
    expect(segundo.headers.get("content-type")).toBe("image/png");
    expect(decodeURIComponent(segundo.headers.get("x-zeris-nome")!)).toBe("página 2.png");
    expect(await segundo.clone().text()).toBe("foto 2");
    // Nada vai à rede nem entra na casca.
    expect(sw.fetch).not.toHaveBeenCalled();
    expect([...sw.armazenados.get("zeris-casca-v2")!.keys()]).toEqual(ARQUIVOS);
  });

  it("compartilhamento sem arquivo (só texto) leva à captura dizendo que nada chegou", async () => {
    const sw = carregar(async () => new Response("rede"));
    const corpo = new FormData();
    corpo.append("texto", "só um texto");
    const r = await sw.pedir("/compartilhar", { method: "POST", mode: "navigate", corpo });
    expect(new URL(r!.headers.get("location")!).search).toBe("?compartilhado=vazio");
    expect(sw.armazenados.get("zeris-compartilhado")?.size ?? 0).toBe(0);
  });

  it("o que foi compartilhado e esquecido some em 24 h", async () => {
    const sw = carregar(async () => new Response("rede"));
    const velho = String(Date.now() - 25 * 60 * 60 * 1000);
    const novo = String(Date.now() - 60 * 1000);
    sw.armazenados.set(
      "zeris-compartilhado",
      new Map<string, string | Response>([
        ["/compartilhado/a-1/0", new Response("x", { headers: { "x-zeris-quando": velho } })],
        ["/compartilhado/b-2/0", new Response("y", { headers: { "x-zeris-quando": novo } })],
      ]),
    );
    await sw.ciclo("activate");
    expect([...sw.armazenados.get("zeris-compartilhado")!.keys()]).toEqual(["/compartilhado/b-2/0"]);
  });
});

describe("manifest", () => {
  const manifesto = JSON.parse(readFileSync(fileURLToPath(new URL("../public/manifest.webmanifest", import.meta.url)), "utf8"));

  it("Compartilhar → ZERIS manda os arquivos ao service worker, no campo que ele lê", () => {
    const alvo = manifesto.share_target;
    expect(alvo).toMatchObject({ action: "/compartilhar", method: "POST", enctype: "multipart/form-data" });
    expect(alvo.params.files[0].name).toBe("arquivos");
    expect(alvo.params.files[0].accept).toEqual(expect.arrayContaining(["image/jpeg", "image/heic", "application/pdf"]));
    const sw = readFileSync(fileURLToPath(new URL("../pwa/sw.js", import.meta.url)), "utf8");
    expect(sw).toContain('getAll("arquivos")');
  });

  it("atalho Atestado abre a captura, com ícone que existe", () => {
    const atestado = manifesto.shortcuts.find((a: { name: string }) => a.name === "Atestado");
    expect(atestado.url).toBe("/capturar?modo=atestado");
    for (const i of atestado.icons) expect(() => readFileSync(fileURLToPath(new URL(`../public${i.src}`, import.meta.url)))).not.toThrow();
  });
});
