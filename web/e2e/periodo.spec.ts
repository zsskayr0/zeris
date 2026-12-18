// Cargo antigo lançado pela tabela de linhas (D53), contra o servidor real. Dados sintéticos.
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

test("lançar o cargo antigo de uma pessoa adicionando uma linha na tabela", async ({ page, baseURL }) => {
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

  await page.getByRole("button", { name: "Editar linhas de cargos" }).click();
  const form = page.getByRole("form", { name: "Editar linhas de cargos" });
  // A linha atual passa a terminar em 31/05/2025 e uma nova, em aberto, começa depois com o cargo atual.
  await form.getByRole("button", { name: /^Cargo:/ }).click();
  await page.getByRole("option", { name: `Auxiliar ${s}` }).click();
  await form.getByRole("button", { name: "Adicionar linha" }).click();
  const linhas = form.getByRole("listitem", { name: /^Linha/ });
  await linhas.nth(0).getByRole("switch", { name: "Em aberto" }).click();
  await linhas.nth(0).getByRole("textbox", { name: "Último dia" }).fill("31/05/2025");
  await linhas.nth(0).getByRole("textbox", { name: "Último dia" }).press("Tab");
  await linhas.nth(1).getByRole("button", { name: /^Cargo:/ }).click();
  await page.getByRole("option", { name: `Supervisora ${s}` }).click();
  await linhas.nth(1).getByRole("textbox", { name: "Início" }).fill("01/06/2025");
  await linhas.nth(1).getByRole("textbox", { name: "Início" }).press("Tab");
  await form.getByRole("button", { name: "Salvar linhas" }).click();
  await expect(page.getByText("Linhas salvas.")).toBeVisible();
  const trilha = page.getByRole("heading", { name: "Cargos" }).locator("xpath=../..");
  await expect(trilha).toContainText(`Auxiliar ${s}`);
  await expect(trilha).toContainText("15/01/24 – 31/05/25");
  await expect(trilha).toContainText(`Supervisora ${s}`);
});
