// Adicionar período de cargo (histórico antigo num passo só), contra o servidor real. Dados sintéticos.
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

test("lançar o cargo antigo de uma pessoa com início e fim, vendo a prévia", async ({ page, baseURL }) => {
  const s = `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
  await entrarComoDirecao(page);
  const enviar = async (caminho: string, data: unknown) => {
    const r = await page.request.post(caminho, { data, headers: { Origin: baseURL!, "Idempotency-Key": crypto.randomUUID() } });
    expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
    return (await r.json()) as { id: string };
  };
  const atual = await enviar("/api/v1/cargos", { nome: `Supervisora ${s}` });
  await enviar("/api/v1/cargos", { nome: `Auxiliar ${s}` });
  const pessoa = await enviar("/api/v1/pessoas", { nome: `Periodo ${s} Sintética`, tipo: "clt", inicio: "2024-01-15", cargo_id: atual.id, tipo_escala: "expediente_5x2", turno: "D" });
  await page.goto(`/pessoas/${pessoa.id}?aba=vinculo`);

  await page.getByRole("button", { name: "Adicionar período de cargo" }).click();
  const dlg = page.getByRole("dialog", { name: "Período · Cargo" });
  await dlg.getByRole("button", { name: /^Cargo:/ }).click();
  await page.getByRole("option", { name: `Auxiliar ${s}` }).click();
  await dlg.getByRole("textbox", { name: "Início" }).fill("15/01/2024");
  await dlg.getByRole("radio", { name: "Até a data" }).click();
  await dlg.getByRole("textbox", { name: "Último dia" }).fill("31/05/2025");
  const previa = dlg.getByRole("list", { name: "Como fica" });
  await expect(previa).toContainText(`Auxiliar ${s}`);
  await expect(previa).toContainText(`Supervisora ${s}`);
  await dlg.getByRole("button", { name: "Salvar" }).click();
  await expect(dlg).toHaveCount(0);
  const trilha = page.getByRole("heading", { name: "Cargos" }).locator("xpath=../..");
  await expect(trilha).toContainText(`Auxiliar ${s}`);
  await expect(trilha).toContainText("15/01/24 – 31/05/25");
  await expect(trilha).toContainText(`Supervisora ${s}`);
});
