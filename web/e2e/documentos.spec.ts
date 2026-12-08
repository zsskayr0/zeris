// Documentos contra o servidor real (F1, fatia 3): captura pelo Compartilhar, "A classificar" com tempo medido e o papel
// Consulta, que só envia. Pessoas, equipes e arquivos são fictícios e gerados na hora (ADR 0016).
import { type APIRequestContext, expect, type Page, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";
import { pngFicticio } from "./ficticios";

const sufixo = () => `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
const hojeNaCasa = () => new Intl.DateTimeFormat("en-CA", { timeZone: "America/Sao_Paulo" }).format(new Date());
const curta = (iso: string) => `${iso.slice(8, 10)}/${iso.slice(5, 7)}`;
const somar = (iso: string, n: number) => new Date(Date.parse(`${iso}T12:00:00Z`) + n * 86_400_000).toISOString().slice(0, 10);

async function api<T>(request: APIRequestContext, base: string, metodo: "get" | "post", caminho: string, corpo?: unknown, chave?: string): Promise<T> {
  const r = await request[metodo](`${base}${caminho}`, {
    ...(corpo !== undefined ? { data: corpo } : {}),
    headers: { Origin: base, ...(chave ? { "Idempotency-Key": chave } : {}) },
  });
  expect(r.ok(), `${metodo.toUpperCase()} ${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
  return (await r.json()) as T;
}

/** Uma pessoa com plantão diurno hoje (12x36 com âncora hoje): aparece entre as escaladas. */
async function pessoaEscalada(request: APIRequestContext, base: string, nome: string) {
  const s = sufixo();
  const hoje = hojeNaCasa();
  const equipe = await api<{ id: string }>(request, base, "post", "/api/v1/equipes", {
    codigo: `D${s}`.toUpperCase().slice(0, 8),
    nome: `Diurna Docs ${s}`,
    turno: "D",
    hora_inicio: "07:00",
    hora_fim: "19:00",
    ancora: hoje,
    vigente_desde: "2026-01-01",
  });
  const cargo = await api<{ id: string }>(request, base, "post", "/api/v1/cargos", { nome: `Cuidadora Docs ${s}` });
  return api<{ id: string }>(
    request,
    base,
    "post",
    "/api/v1/pessoas",
    { nome, tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "plantao_12x36", equipe_id: equipe.id },
    `e2e-docs-${s}`,
  );
}

async function esperarServiceWorker(page: Page) {
  await page.evaluate(async () => {
    await navigator.serviceWorker.ready;
    if (!navigator.serviceWorker.controller) {
      await new Promise((ok) => navigator.serviceWorker.addEventListener("controllerchange", ok, { once: true }));
    }
  });
}

/** O que o sistema do celular faz no Compartilhar → ZERIS: um POST multipart para o `action` do share_target. */
async function compartilhar(page: Page, fotos: { nome: string; bytes: Buffer }[]) {
  await page.evaluate((fotos: { nome: string; bytes: number[] }[]) => {
    const form = document.createElement("form");
    form.method = "POST";
    form.action = "/compartilhar";
    form.enctype = "multipart/form-data";
    const entrada = document.createElement("input");
    entrada.type = "file";
    entrada.name = "arquivos";
    entrada.multiple = true;
    const dt = new DataTransfer();
    for (const f of fotos) dt.items.add(new File([new Uint8Array(f.bytes)], f.nome, { type: "image/png" }));
    entrada.files = dt.files;
    form.append(entrada);
    document.body.append(form);
    form.submit();
  }, fotos.map((f) => ({ nome: f.nome, bytes: [...f.bytes] })));
}

test.describe("documentos", () => {
  test("compartilhar 2 fotos → atestado de 2 dias salvo e ligado", async ({ page, baseURL }) => {
    const base = baseURL!;
    await entrarComoDirecao(page);
    // Depois de entrar (no celular, a Direção abre no "Agora"): a captura é a tela do celular.
    await page.setViewportSize({ width: 390, height: 844 });
    const nome = `Rita Atestado ${sufixo()}`;
    const pessoa = await pessoaEscalada(page.request, base, nome);
    await esperarServiceWorker(page);

    await compartilhar(page, [
      { nome: "IMG_0001.png", bytes: pngFicticio(600, 800) },
      { nome: "IMG_0002.png", bytes: pngFicticio(600, 801) },
    ]);
    await expect(page).toHaveURL(/\/capturar\?compartilhado=/);
    await expect(page.getByText("2 páginas")).toBeVisible();

    await page.getByRole("group", { name: "Escaladas hoje ou ontem" }).getByRole("button", { name: nome }).click();
    await page.getByRole("radio", { name: "2 dias" }).click();
    const hoje = hojeNaCasa();
    await expect(page.getByText(`${curta(hoje)} a ${curta(somar(hoje, 1))}`)).toBeVisible();
    await page.getByRole("button", { name: "Salvar" }).click();

    const guardado = page.getByRole("region", { name: "Guardado" });
    await expect(guardado.getByText("Guardado ✓")).toBeVisible();
    await expect(guardado.getByText(`Atestado de ${nome}, ${curta(hoje)} a ${curta(somar(hoje, 1))}.`)).toBeVisible();
    await expect(guardado.getByText(/Afeta \d+ plant|não afeta/)).toBeVisible();
    await expect(guardado.getByText(/protegido/)).toBeVisible();
    // Nenhum valor de benefício na resposta da tela.
    await expect(guardado.getByText(/R\$/)).toHaveCount(0);

    // O compartilhado saiu do aparelho; no servidor, um documento de 2 páginas ligado a uma ocorrência.
    expect(await page.evaluate(async () => (await (await caches.open("zeris-compartilhado")).keys()).length)).toBe(0);
    const docs = await api<Array<{ paginas: unknown[]; ligacoes: Array<{ alvo_tipo: string }>; origem: string }>>(
      page.request,
      base,
      "get",
      `/api/v1/pessoas/${pessoa.id}/documentos`,
    );
    expect(docs).toHaveLength(1);
    expect(docs[0]!.paginas).toHaveLength(2);
    expect(docs[0]!.origem).toBe("compartilhamento");
    expect(docs[0]!.ligacoes.map((l) => l.alvo_tipo)).toContain("ocorrencia");
  });
});

test("classificar com sugestão (meta < 10 s por documento)", async ({ page, baseURL }) => {
  const base = baseURL!;
  await entrarComoDirecao(page);
  const s = sufixo();
  const nomes = [`Bruna Sugestao ${s}`, `Celia Sugestao ${s}`];
  const pessoas = await Promise.all(nomes.map((n) => pessoaEscalada(page.request, base, n)));

  // Dois atestados "a classificar" com o nome da pessoa no arquivo (como chegam da pasta do Drive ou do celular).
  for (const [i, n] of nomes.entries()) {
    const r = await page.request.post(`${base}/api/v1/arquivos`, {
      data: pngFicticio(500 + i, 700),
      headers: { Origin: base, "Content-Type": "application/octet-stream" },
    });
    expect(r.ok()).toBe(true);
    const { sha256 } = (await r.json()) as { sha256: string };
    await api(page.request, base, "post", "/api/v1/documentos/a-classificar", { arquivo_sha256: sha256, nome_original: `atestado ${n}.png`, origem: "upload" }, `e2e-fila-${s}-${i}`);
  }

  await page.goto("/documentos/a-classificar");
  await expect(page.getByRole("heading", { name: "A classificar" })).toBeVisible();
  const tempos: number[] = [];
  for (const [i, n] of nomes.entries()) {
    const comeco = Date.now();
    if (i === 0) await page.getByRole("button", { name: new RegExp(`^atestado ${n}\.png`) }).click();
    const form = page.getByRole("region", { name: "Classificação" });
    await expect(form.getByText(`atestado ${n}.png`).first()).toBeVisible();
    // Sugestões: pessoa pelo nome do arquivo e categoria pela palavra "atestado".
    await expect(form.getByRole("button", { name: new RegExp(`Pessoa: ${n}`) })).toBeVisible();
    await expect(form.getByText("sugerido")).toHaveCount(3);
    if (i === 0) {
      // A prévia isolada (iframe sandbox, origem opaca) desenhou a imagem.
      const quadro = page.frameLocator('iframe[sandbox="allow-scripts"]');
      await expect(quadro.locator("canvas.folha")).toBeVisible();
    }
    await page.keyboard.press("Enter");
    await expect(page.getByText(new RegExp(`^${i + 1} de \\d+ classificados$`))).toBeVisible();
    tempos.push(Date.now() - comeco);
  }
  const media = tempos.reduce((a, b) => a + b, 0) / tempos.length;
  console.log(`classificar com sugestão: ${tempos.map((t) => `${(t / 1000).toFixed(2)} s`).join(", ")} (média ${(media / 1000).toFixed(2)} s)`);
  expect(media).toBeLessThan(10_000);

  for (const p of pessoas) {
    const docs = await api<Array<{ categoria_nome: string; estado: string }>>(page.request, base, "get", `/api/v1/pessoas/${p.id}/documentos`);
    expect(docs.map((d) => [d.categoria_nome, d.estado])).toEqual([["Atestado", "ativo"]]);
  }
});

test("Consulta só envia", async ({ page, baseURL, browser }) => {
  const base = baseURL!;
  await entrarComoDirecao(page);
  const s = sufixo();
  const convite = await api<{ link: string }>(page.request, base, "post", "/api/v1/convites", { nome: `Consulta Docs ${s}`, papel: "consulta" });
  const token = convite.link.split("/convite/")[1]!;

  const ctx = await browser.newContext({ baseURL: base, locale: "pt-BR", timezoneId: "America/Sao_Paulo", serviceWorkers: "block" });
  const consulta = await ctx.newPage();
  await api(consulta.request, base, "post", "/api/v1/convites/aceitar", { token, login: `consulta.${s}`, senha: "frase-sintetica-consulta", dispositivo: "E2E" });

  await consulta.goto("/documentos");
  await expect(consulta).toHaveURL(/\/capturar$/);
  const menu = consulta.getByRole("navigation", { name: "Principal" });
  await expect(menu.getByRole("link", { name: "Enviar documento" })).toBeVisible();
  await expect(menu.getByRole("link", { name: /Documentos/ })).toHaveCount(0);

  await consulta.getByTestId("entrada-arquivo").nth(1).setInputFiles({ name: `ficha ${s}.png`, mimeType: "image/png", buffer: pngFicticio(400, 600) });
  await expect(consulta.getByText("1 página")).toBeVisible();
  await expect(consulta.getByText("De quem é?")).toHaveCount(0);
  await expect(consulta.getByRole("button", { name: "Salvar" })).toHaveCount(0);
  await consulta.getByRole("button", { name: "Enviar" }).click();
  await expect(consulta.getByText("Guardado ✓")).toBeVisible();

  // Não lista nem abre documentos.
  for (const caminho of ["/api/v1/documentos", "/api/v1/documentos/a-classificar"]) {
    expect((await consulta.request.get(`${base}${caminho}`)).status(), caminho).toBe(403);
  }
  await ctx.close();

  // A Direção vê o envio na fila, sem pessoa.
  const fila = await api<{ itens: Array<{ pessoa_id: string | null; versoes: Array<{ nome_original: string | null }> }> }>(
    page.request,
    base,
    "get",
    "/api/v1/documentos/a-classificar?limite=200",
  );
  const enviado = fila.itens.find((d) => d.versoes.some((v) => v.nome_original === `ficha ${s}.png`));
  expect(enviado?.pessoa_id ?? null).toBeNull();
});
