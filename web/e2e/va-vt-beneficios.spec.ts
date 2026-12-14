// Benefícios do mês contra o servidor real (F3, fatia 2): calcular M → abrir "Como chegou" → ajustar com motivo →
// recalcular mantém o ajuste. Fechamento (fatia 3): aprovar, um atestado depois muda a conta, levar para o mês seguinte
// ou retificar e lançar a compensação. Pessoa e valores sintéticos (ADR 0016): 5x2 desde janeiro, recebe VA, R$ 20/dia.
import { type APIRequestContext, expect, type Page, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

const sufixo = () => `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;

async function api<T>(request: APIRequestContext, base: string, metodo: "post", caminho: string, corpo: unknown): Promise<T> {
  const r = await request[metodo](`${base}${caminho}`, { data: corpo, headers: { Origin: base, "Idempotency-Key": crypto.randomUUID() } });
  expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
  return (await r.json()) as T;
}

/** Pessoa 5x2 desde janeiro que recebe VA, com o VA por dia vigente; devolve o id da pessoa. */
async function pessoaComVa(request: APIRequestContext, base: string, nome: string, s: string): Promise<string> {
  const cargo = await api<{ id: string }>(request, base, "post", "/api/v1/cargos", { nome: `Cuidadora Benefícios ${s}` });
  const pessoa = await api<{ id: string }>(request, base, "post", "/api/v1/pessoas", {
    nome,
    tipo: "clt",
    inicio: "2026-01-05",
    cargo_id: cargo.id,
    tipo_escala: "expediente_5x2",
    turno: "D",
  });
  const perfil = (await (await request.get(`${base}/api/v1/pessoas/${pessoa.id}`)).json()) as { vinculos: Array<{ id: string }> };
  await api(request, base, "post", `/api/v1/vinculos/${perfil.vinculos[0]!.id}/elegibilidade`, {
    tipo: "mudanca",
    a_partir_de: "2026-01-05",
    valor: { va: true, vt: false, adiantamento: false },
    motivo: "Teste sintético",
  });
  // Os testes dividem o servidor: se o valor já vigora desde janeiro, o 422 `vigencia_anterior` é esperado.
  const r = await request.put(`${base}/api/v1/parametros/va_dia`, {
    data: { a_partir_de: "2026-01-01", valor: 2_000, motivo: "Valor sintético" },
    headers: { Origin: base, "Idempotency-Key": crypto.randomUUID() },
  });
  if (!r.ok()) expect(await r.text()).toContain("vigencia_anterior");
  return pessoa.id;
}

/** Calcula a competência pela tela, aprova e devolve a linha da pessoa. */
async function calcularEAprovar(page: Page, competencia: string, mes: string, nome: string) {
  await page.goto(`/beneficios?competencia=${competencia}`);
  await page.getByRole("button", { name: /^(Calcular|Recalcular)$/ }).click();
  await expect(page.getByRole("button", { name: `VA de ${nome}` })).toBeVisible();
  await page.getByRole("button", { name: "Aprovar" }).click();
  await page.getByRole("dialog", { name: `Aprovar ${mes}?` }).getByRole("button", { name: "Aprovar" }).click();
  await expect(page.getByText("Aprovado.")).toBeVisible();
  await expect(page.getByRole("list", { name: "Estado do fechamento" }).locator('[aria-current="step"]')).toHaveText("Aprovado v1");
  await expect(page.getByRole("button", { name: "Recalcular" })).toHaveCount(0);
}

/** Atestado de um dia (o que muda a conta do mês seguinte, já aprovado). */
async function atestar(request: APIRequestContext, base: string, pessoa: string, data: string) {
  const tipos = (await (await request.get(`${base}/api/v1/ocorrencia-tipos`)).json()) as Array<{ id: string; nome: string }>;
  await api(request, base, "post", "/api/v1/ocorrencias", { pessoa_id: pessoa, tipo_id: tipos.find((t) => t.nome === "Atestado")!.id, inicio: data });
}

test("aprovar → atestado depois → a deriva aparece → levar para o mês seguinte", async ({ page, baseURL }) => {
  const base = baseURL!;
  const s = sufixo();
  const nome = `Deriva ${s} Sintética`;
  await page.setViewportSize({ width: 1500, height: 1000 });
  await entrarComoDirecao(page);
  const pessoa = await pessoaComVa(page.request, base, nome, s);

  await calcularEAprovar(page, "2026-04", "abr/2026", nome);
  await atestar(page.request, base, pessoa, "2026-03-10");

  await page.reload();
  await expect(page.getByText("Mudou desde a aprovação")).toBeVisible();
  await page.getByRole("button", { name: "Ver o que mudou" }).click();
  const dlg = page.getByRole("dialog", { name: "Mudou desde a aprovação" });
  const mudou = dlg.getByRole("listitem").filter({ hasText: nome }).first();
  await expect(mudou).toContainText("desconta 1 dia");
  await expect(mudou.getByRole("link", { name: /Atestado · 10\/03/ })).toBeVisible();
  await dlg.getByRole("radio", { name: /^Levar para mai\/2026/ }).check();
  await dlg.getByRole("button", { name: "Levar para mai/2026" }).click();
  await expect(page.getByText("Vai para o ajuste de mai/2026.")).toBeVisible();
  await expect(page.getByText("Mudou desde a aprovação")).toHaveCount(0);
});

test("enviado → atestado depois → retificar → compensação → lançar", async ({ page, baseURL }) => {
  const base = baseURL!;
  const s = sufixo();
  const nome = `Compensada ${s} Sintética`;
  await page.setViewportSize({ width: 1500, height: 1000 });
  await entrarComoDirecao(page);
  const pessoa = await pessoaComVa(page.request, base, nome, s);

  await calcularEAprovar(page, "2026-06", "jun/2026", nome);
  await page.getByRole("button", { name: "Marcar como enviado" }).click();
  await page.getByRole("dialog", { name: "Marcar como enviado" }).getByRole("button", { name: "Marcar" }).click();
  await expect(page.getByRole("list", { name: "Estado do fechamento" }).locator('[aria-current="step"]')).toContainText("Enviado em");
  await atestar(page.request, base, pessoa, "2026-05-12");

  await page.reload();
  await page.getByRole("button", { name: "Ver o que mudou" }).click();
  const dlg = page.getByRole("dialog", { name: "Mudou desde a aprovação" });
  await expect(dlg.getByRole("radio", { name: /^Levar para jul\/2026 · sugerido/ })).toBeChecked();
  await dlg.getByRole("radio", { name: "Retificar (v2)" }).check();
  await dlg.getByLabel("Motivo").fill("Atestado sintético entregue depois");
  await dlg.getByRole("button", { name: "Retificar" }).click();
  await expect(page.getByText(/^Retificado\. \d+ compensaç(ão|ões) pendentes?\.$/)).toBeVisible();

  const compensacoes = page.getByRole("region", { name: "Compensações pendentes" });
  const item = compensacoes.getByRole("listitem").filter({ hasText: nome });
  await item.getByRole("button", { name: "Lançar em…" }).click();
  const lancar = page.getByRole("dialog", { name: "Lançar compensação" });
  await lancar.getByRole("button", { name: "Lançar" }).click();
  await expect(page.getByText(/^Compensação lançada em /)).toBeVisible();
  await expect(item).toHaveCount(0);
});

test("calcular M → Como chegou → ajustar com motivo → recalcular mantém o ajuste", async ({ page, baseURL }) => {
  const base = baseURL!;
  const s = sufixo();
  const nome = `Beneficiada ${s} Sintética`;
  await page.setViewportSize({ width: 1500, height: 1000 });
  await entrarComoDirecao(page);

  await test.step("pessoa 5x2 que recebe VA e o VA por dia vigente", async () => {
    await pessoaComVa(page.request, base, nome, s);
  });

  const linha = page.getByRole("row", { name: new RegExp(nome) });
  const va = linha.getByRole("button", { name: `VA de ${nome}` });

  await test.step("calcular março: 22 dias úteis × R$ 20,00", async () => {
    await page.goto("/beneficios?competencia=2026-03");
    await expect(page.getByRole("heading", { name: "Benefícios do mês" })).toBeVisible();
    await page.getByRole("button", { name: /^(Calcular|Recalcular)$/ }).click();
    await expect(va).toHaveText(/R\$\s440,00/);
  });

  await test.step("Como chegou mostra a conta e a base", async () => {
    await va.click();
    const balao = page.getByRole("dialog", { name: `Como chegou: VA de ${nome}` });
    await expect(balao).toContainText("22 dias úteis");
    await expect(balao).toContainText("desde 01/01/2026");
    await expect(balao).toContainText("va_v2");
    await balao.getByRole("button", { name: "Ajustar" }).click();
  });

  await test.step("ajustar para R$ 460,00 com motivo", async () => {
    const dlg = page.getByRole("dialog", { name: "Ajustar VA" });
    await dlg.getByLabel("Valor final").fill("460,00");
    await dlg.getByLabel("Motivo").fill("Ajuste sintético");
    await dlg.getByRole("button", { name: "Salvar" }).click();
    await expect(page.getByText("Ajuste salvo.")).toBeVisible();
    await expect(va).toHaveText(/R\$\s460,00/);
  });

  await test.step("recalcular pede confirmação e mantém o ajuste", async () => {
    await page.getByRole("button", { name: "Recalcular" }).click();
    const conf = page.getByRole("dialog", { name: "Recalcular mar/2026?" });
    await conf.getByRole("button", { name: "Recalcular" }).click();
    await expect(page.getByText("Recalculado.")).toBeVisible();
    await expect(va).toHaveText(/R\$\s460,00/);
    await va.click();
    await expect(page.getByRole("dialog", { name: `Como chegou: VA de ${nome}` })).toContainText("Ajuste sintético");
    await page.keyboard.press("Escape");
  });

  await test.step("exportar baixa o XLSX", async () => {
    const download = page.waitForEvent("download");
    await page.getByRole("button", { name: "Exportar" }).click();
    expect((await download).suggestedFilename()).toMatch(/\.xlsx$/);
  });
});
