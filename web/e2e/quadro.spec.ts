// Quadro contra o servidor real (F1, fatia 4a; D35): por plantão, arrastar um cartão para outro plantão, confirmar
// "a partir de" e conferir no Agora; por departamento (o padrão), arrastar, confirmar e desfazer. Equipes e pessoas são fictícias, criadas na hora
// (ADR 0016). As equipes começam às 06:00 e 06:30 para ficarem nas primeiras colunas do quadro.
import { type APIRequestContext, expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

const DIA = "2026-06-10";
const MANHA = new Date(`${DIA}T10:00:00-03:00`);
const VESPERA = "2026-06-09";
const sufixo = () => `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;

async function criar<T>(request: APIRequestContext, base: string, caminho: string, corpo: unknown, chave?: string): Promise<T> {
  const r = await request.post(`${base}${caminho}`, { data: corpo, headers: { Origin: base, ...(chave ? { "Idempotency-Key": chave } : {}) } });
  expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
  return (await r.json()) as T;
}

test("arrastar para outra equipe e conferir no Agora", async ({ page, baseURL }) => {
  const base = baseURL!;
  const s = sufixo();
  const nome = `Lia Remanejada ${s}`;
  const equipe = (codigo: string, hora: string, ancora: string, rotulo: string) =>
    criar<{ id: string }>(page.request, base, "/api/v1/equipes", {
      codigo,
      nome: `${rotulo} ${s}`,
      turno: "D",
      hora_inicio: hora,
      hora_fim: hora.replace(/^06/, "18"),
      ancora,
      vigente_desde: "2026-01-01",
    });
  const hoje = `Q${s}`.toUpperCase().slice(0, 8);
  const amanha = `R${s}`.toUpperCase().slice(0, 8);
  await page.setViewportSize({ width: 1600, height: 1000 });
  await entrarComoDirecao(page);

  await test.step("uma equipe trabalha hoje (vazia) e outra não, com a Lia", async () => {
    await equipe(hoje, "06:00", DIA, "Plantão de hoje");
    const outra = await equipe(amanha, "06:30", VESPERA, "Plantão de amanhã");
    const cargo = await criar<{ id: string }>(page.request, base, "/api/v1/cargos", { nome: `Cuidadora Quadro ${s}` });
    await criar(
      page.request,
      base,
      "/api/v1/pessoas",
      { nome, tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "plantao_12x36", equipe_id: outra.id },
      `e2e-quadro-${s}`,
    );
  });

  await page.clock.setFixedTime(MANHA);

  await test.step("no Agora, a Lia ainda não está no plantão de hoje", async () => {
    await page.goto("/agora");
    const plantao = page.getByRole("region", { name: "Em plantão agora" }).getByRole("region", { name: new RegExp(`Plantão de hoje ${s}`) });
    await expect(plantao).toBeVisible();
    await expect(plantao.getByRole("link", { name: nome, exact: true })).toHaveCount(0);
  });

  await test.step("no Quadro, arrasta a Lia para a equipe de hoje e confirma a partir de hoje", async () => {
    await page.goto("/pessoas?aba=quadro&agrupar=plantao");
    const equipes = page.getByRole("list", { name: "Plantões" });
    const destino = equipes.getByRole("listitem", { name: hoje, exact: true });
    const cartao = equipes.getByRole("listitem", { name: amanha, exact: true }).locator("[data-cartao]").filter({ hasText: nome });
    await expect(cartao).toBeVisible();
    const a = (await cartao.boundingBox())!;
    const b = (await destino.boundingBox())!;
    await page.mouse.move(a.x + 30, a.y + a.height / 2);
    await page.mouse.down();
    await page.mouse.move(a.x + 60, a.y + a.height / 2 + 20, { steps: 4 });
    await page.mouse.move(b.x + b.width / 2, b.y + b.height - 30, { steps: 10 });
    await page.mouse.up();

    const dlg = page.getByRole("dialog", { name: `Mover ${nome}` });
    await expect(dlg).toContainText(`de ${amanha} para ${hoje}`);
    await expect(dlg.getByRole("textbox", { name: "A partir de" })).toHaveValue("10/06/2026");
    await expect(dlg.getByRole("radio", { name: "Mudança" })).toBeChecked();
    await dlg.getByRole("button", { name: "Confirmar" }).click();
    await expect(page.getByText(`${nome} está em ${hoje} a partir de 10/06/2026.`)).toBeVisible();
    await expect(page.getByRole("button", { name: "Desfazer" })).toBeVisible();
    await expect(destino.getByText(nome)).toBeVisible();
  });

  await test.step("no Agora, a Lia aparece no plantão de hoje", async () => {
    await page.goto("/agora");
    const plantao = page.getByRole("region", { name: "Em plantão agora" }).getByRole("region", { name: new RegExp(`Plantão de hoje ${s}`) });
    await expect(plantao.getByRole("link", { name: nome, exact: true })).toBeVisible();
  });
});

test("quadro por departamento: arrastar para outro departamento e desfazer", async ({ page, baseURL }) => {
  const base = baseURL!;
  const s = sufixo();
  const nome = `Rui Realocado ${s}`;
  const origem = `Copa ${s}`;
  const destino = `Rouparia ${s}`;
  await page.setViewportSize({ width: 1600, height: 1000 });
  await entrarComoDirecao(page);

  await test.step("dois departamentos no começo da ordem, com o Rui no primeiro", async () => {
    const a = await criar<{ id: string }>(page.request, base, "/api/v1/departamentos", { nome: origem, ordem: 0 });
    await criar(page.request, base, "/api/v1/departamentos", { nome: destino, ordem: 1 });
    const cargo = await criar<{ id: string }>(page.request, base, "/api/v1/cargos", { nome: `Copeiro Quadro ${s}` });
    await criar(
      page.request,
      base,
      "/api/v1/pessoas",
      { nome, tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "expediente_5x2", departamento_id: a.id },
      `e2e-quadro-dep-${s}`,
    );
  });

  await test.step("arrasta o Rui, confirma e desfaz", async () => {
    await page.goto("/pessoas?aba=quadro");
    const colunas = page.getByRole("list", { name: "Departamentos" });
    const alvo = colunas.getByRole("listitem", { name: destino, exact: true });
    const cartao = colunas.getByRole("listitem", { name: origem, exact: true }).locator("[data-cartao]").filter({ hasText: nome });
    await expect(cartao).toBeVisible();
    const a = (await cartao.boundingBox())!;
    const b = (await alvo.boundingBox())!;
    await page.mouse.move(a.x + 30, a.y + a.height / 2);
    await page.mouse.down();
    await page.mouse.move(a.x + 60, a.y + a.height / 2 + 20, { steps: 4 });
    await page.mouse.move(b.x + b.width / 2, b.y + b.height - 30, { steps: 10 });
    await page.mouse.up();

    const dlg = page.getByRole("dialog", { name: `Mover ${nome}` });
    await expect(dlg).toContainText(`de ${origem} para ${destino}`);
    await dlg.getByRole("button", { name: "Confirmar" }).click();
    await expect(page.getByText(new RegExp(`^${nome} está em ${destino} a partir de`))).toBeVisible();
    await expect(alvo.getByText(nome)).toBeVisible();

    await page.getByRole("button", { name: "Desfazer" }).click();
    await expect(page.getByText("Desfeito.")).toBeVisible();
    await expect(colunas.getByRole("listitem", { name: origem, exact: true }).getByText(nome)).toBeVisible();
    await expect(alvo.getByText(nome)).toHaveCount(0);
  });
});
