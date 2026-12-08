// @vitest-environment node
// O service worker da casca (pwa/sw.js): guarda só a casca e nunca a API (ADR 0009, ADR 0014 N1, D3).
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { describe, expect, it, vi } from "vitest";
import { montarSw } from "../pwa/montar.js";

const ORIGEM = "https://zeris.exemplo.ts.net";
const ARQUIVOS = ["/index.html", "/assets/app-abc123.js", "/assets/app-abc123.css", "/icones/icone-192.png"];

type Pedido = { method: string; url: string; mode: string };
type Evento = { request?: Pedido; waitUntil?: (p: Promise<unknown>) => void; respondWith?: (p: Promise<Response>) => void };

/** Carrega o modelo como o build faz (versão e lista trocadas) num `self` falso, com cache e rede falsos. */
function carregar(rede: (p: Pedido) => Promise<Response>) {
  const modelo = readFileSync(fileURLToPath(new URL("../pwa/sw.js", import.meta.url)), "utf8");
  const fonte = montarSw(modelo, "v2", ARQUIVOS);

  const ouvintes = new Map<string, (e: Evento) => void>();
  const armazenados = new Map<string, Map<string, string>>([
    ["zeris-casca-v1", new Map([["/index.html", "casca antiga"]])],
    ["outro-cache", new Map()],
  ]);
  const caminho = (p: Pedido | string) => (typeof p === "string" ? p : new URL(p.url).pathname);
  const caches = {
    open: async (nome: string) => {
      const c = armazenados.get(nome) ?? new Map<string, string>();
      armazenados.set(nome, c);
      return { addAll: async (urls: string[]) => urls.forEach((u) => c.set(u, `casca:${u}`)) };
    },
    keys: async () => [...armazenados.keys()],
    delete: async (nome: string) => armazenados.delete(nome),
    match: async (p: Pedido | string, o: { cacheName: string }) => {
      const corpo = armazenados.get(o.cacheName)?.get(caminho(p));
      return corpo === undefined ? undefined : new Response(corpo);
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
  async function pedir(caminhoOuUrl: string, { method = "GET", mode = "cors" } = {}) {
    let resposta = null as Promise<Response> | null;
    const url = caminhoOuUrl.startsWith("http") ? caminhoOuUrl : `${ORIGEM}${caminhoOuUrl}`;
    ouvintes.get("fetch")?.({ request: { method, url, mode }, respondWith: (p) => (resposta = p) });
    return resposta ? await resposta : null;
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
    expect([...sw.armazenados.keys()].sort()).toEqual(["outro-cache", "zeris-casca-v2"]);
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
});
