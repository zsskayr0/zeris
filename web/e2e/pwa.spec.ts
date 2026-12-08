// App instalável (ADR 0009) contra o servidor real: manifest, ícones, casca que abre sem rede e estados de conexão.
import { expect, test } from "@playwright/test";

test("manifest com ícones, os atalhos Atestado e Agora e o Compartilhar, servidos pelo próprio ZERIS", async ({ request }) => {
  const r = await request.get("/manifest.webmanifest");
  expect(r.ok()).toBe(true);
  const m = (await r.json()) as {
    start_url: string;
    display: string;
    icons: { src: string; purpose: string }[];
    shortcuts: { name: string; url: string; icons: { src: string }[] }[];
    share_target: { action: string; method: string };
  };
  expect(m.start_url).toBe("/");
  expect(m.display).toBe("standalone");
  expect(m.icons.some((i) => i.purpose === "maskable")).toBe(true);
  expect(m.shortcuts).toEqual([
    expect.objectContaining({ name: "Atestado", url: "/capturar?modo=atestado" }),
    expect.objectContaining({ name: "Agora", url: "/agora" }),
  ]);
  expect(m.share_target).toMatchObject({ action: "/compartilhar", method: "POST" });
  for (const i of [...m.icons, ...m.shortcuts.flatMap((a) => a.icons)]) expect((await request.get(i.src)).ok(), i.src).toBe(true);
  // O worker nunca fica em cache do navegador: a versão nova chega na próxima abertura.
  const sw = await request.get("/sw.js");
  expect(sw.ok()).toBe(true);
  expect(sw.headers()["cache-control"]).toContain("no-store");
});

test("sem rede, a casca abre e diz que o aparelho está sem internet, sem dado nenhum", async ({ page, context }) => {
  await page.goto("/");
  await expect(page.getByRole("heading").first()).toBeVisible();
  // Espera o worker assumir a página (instalado com a casca inteira).
  await page.evaluate(async () => {
    await navigator.serviceWorker.ready;
    if (!navigator.serviceWorker.controller) {
      await new Promise((ok) => navigator.serviceWorker.addEventListener("controllerchange", ok, { once: true }));
    }
  });
  const guardado = await page.evaluate(async () => {
    const nomes = await caches.keys();
    const urls = (await Promise.all(nomes.map(async (n) => (await (await caches.open(n)).keys()).map((r) => new URL(r.url).pathname)))).flat();
    return { nomes, urls };
  });
  // A casca e, vazio, o lugar dos arquivos compartilhados (só até a captura pegá-los).
  expect(guardado.nomes.filter((n) => n !== "zeris-compartilhado")).toEqual([expect.stringMatching(/^zeris-casca-[0-9a-f]{12}$/)]);
  expect(guardado.urls.filter((u) => u.startsWith("/compartilhado/"))).toEqual([]);
  expect(guardado.urls).toContain("/index.html");
  expect(guardado.urls.filter((u) => u.startsWith("/api") || u.startsWith("/health"))).toEqual([]);

  await context.setOffline(true);
  await page.reload();
  await expect(page.getByRole("heading", { name: "Sem internet neste aparelho." })).toBeVisible({ timeout: 15_000 });
  await expect(page.getByText("Nada fica guardado neste aparelho.", { exact: false })).toBeVisible();

  await context.setOffline(false);
  await expect(page.getByRole("heading", { name: "Sem internet neste aparelho." })).toBeHidden({ timeout: 15_000 });
});

test.describe("com o proxy respondendo no lugar do ZERIS", () => {
  test.use({ serviceWorkers: "block" });

  test("servidor fora do ar mostra desde quando, e não erro de tela", async ({ page }) => {
    await page.route(/\/(api|health)\//, (rota) => rota.fulfill({ status: 502, body: "Bad Gateway" }));
    await page.goto("/");
    await expect(page.getByRole("heading", { name: /^O servidor está fora do ar desde \d{2}:\d{2}\.$/ })).toBeVisible({ timeout: 15_000 });
    await expect(page.getByText("Tentando de novo a cada 15 segundos.")).toBeVisible();
    await expect(page.getByText("Algo deu errado")).toHaveCount(0);
  });

  test("Tailscale desligado (pedido sem resposta) é diferente de sem internet", async ({ page }) => {
    await page.route(/\/(api|health)\//, (rota) => rota.abort("connectionrefused"));
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "Não foi possível chegar ao servidor." })).toBeVisible({ timeout: 15_000 });
    await expect(page.getByText("Confira se o Tailscale está ligado neste aparelho.")).toBeVisible();
  });
});
