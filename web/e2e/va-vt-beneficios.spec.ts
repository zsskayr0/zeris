// Benefícios do mês contra o servidor real (F3, fatia 2): calcular M → abrir "Como chegou" → ajustar com motivo →
// recalcular mantém o ajuste. Pessoa e valores sintéticos (ADR 0016): 5x2 desde janeiro, recebe VA, VA/dia de R$ 20.
import { type APIRequestContext, expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

const sufixo = () => `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;

async function api<T>(request: APIRequestContext, base: string, metodo: "post" | "put", caminho: string, corpo: unknown): Promise<T> {
  const r = await request[metodo](`${base}${caminho}`, { data: corpo, headers: { Origin: base, "Idempotency-Key": crypto.randomUUID() } });
  expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
  return (await r.json()) as T;
}

test("calcular M → Como chegou → ajustar com motivo → recalcular mantém o ajuste", async ({ page, baseURL }) => {
  const base = baseURL!;
  const s = sufixo();
  const nome = `Beneficiada ${s} Sintética`;
  await page.setViewportSize({ width: 1500, height: 1000 });
  await entrarComoDirecao(page);

  await test.step("pessoa 5x2 que recebe VA e o VA por dia vigente", async () => {
    const cargo = await api<{ id: string }>(page.request, base, "post", "/api/v1/cargos", { nome: `Cuidadora Benefícios ${s}` });
    const pessoa = await api<{ id: string }>(page.request, base, "post", "/api/v1/pessoas", {
      nome,
      tipo: "clt",
      inicio: "2026-01-05",
      cargo_id: cargo.id,
      tipo_escala: "expediente_5x2",
      turno: "D",
    });
    const perfil = (await (await page.request.get(`${base}/api/v1/pessoas/${pessoa.id}`)).json()) as { vinculos: Array<{ id: string }> };
    await api(page.request, base, "post", `/api/v1/vinculos/${perfil.vinculos[0]!.id}/elegibilidade`, {
      tipo: "mudanca",
      a_partir_de: "2026-01-05",
      valor: { va: true, vt: false, adiantamento: false },
      motivo: "Teste sintético",
    });
    await api(page.request, base, "put", "/api/v1/parametros/va_dia", { a_partir_de: "2026-01-01", valor: 2_000, motivo: "Valor sintético" });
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
