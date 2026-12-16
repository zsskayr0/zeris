// Explorador de documentos contra o servidor real: enviar na Home, pastas, painel, janela e menu. Dados sintéticos.
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

const PNG = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==", "base64");

test("enviar um arquivo solto, abrir a janela e navegar pelas pastas", async ({ page, baseURL }) => {
  const s = Date.now().toString(36).slice(-5);
  await entrarComoDirecao(page);
  const enviar = async (c: string, data: unknown) => {
    const r = await page.request.post(c, { data, headers: { Origin: baseURL!, "Idempotency-Key": crypto.randomUUID() } });
    expect(r.ok(), await r.text()).toBe(true);
    return (await r.json()) as { id: string };
  };
  const departamento = await enviar("/api/v1/departamentos", { nome: "Depto Explorador " + s });
  const cargo = await enviar("/api/v1/cargos", { nome: "Cargo Explorador " + s });
  await enviar("/api/v1/pessoas", { nome: "Pessoa Explorador " + s, tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, departamento_id: departamento.id, tipo_escala: "expediente_5x2", turno: "D" });

  await page.setViewportSize({ width: 1920, height: 1000 });
  await page.goto("/documentos");
  const escolha = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Enviar", exact: true }).click();
  await (await escolha).setFiles({ name: "solto " + s + ".png", mimeType: "image/png", buffer: PNG });
  const tabela = page.getByRole("table", { name: "Arquivos" });
  const solto = tabela.getByRole("button", { name: new RegExp("solto " + s + " a classificar") });
  await solto.click();
  await expect(page.getByRole("complementary", { name: "Painel do documento" })).toBeVisible();
  await page.screenshot({ path: "C:/Users/roque/AppData/Local/Temp/claude/s/113433869460/scratchpad/oc/explorador-painel.png" });
  await solto.click({ button: "right" });
  await expect(page.getByRole("menu")).toBeVisible();
  await page.screenshot({ path: "C:/Users/roque/AppData/Local/Temp/claude/s/113433869460/scratchpad/oc/explorador-menu.png" });
  await page.keyboard.press("Escape");
  await solto.dblclick();
  await expect(page.getByRole("dialog", { name: "solto " + s })).toBeVisible();
  await page.waitForTimeout(1200);
  await page.screenshot({ path: "C:/Users/roque/AppData/Local/Temp/claude/s/113433869460/scratchpad/oc/explorador-janela.png" });
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog", { name: "solto " + s })).toBeHidden();

  // Desligado nas preferências, o clique só seleciona (o usuário é compartilhado: volta ao padrão em seguida).
  const preferir = (documentos_painel: boolean) => page.request.patch("/api/v1/eu/preferencias", { data: { documentos_painel }, headers: { Origin: baseURL! } });
  expect((await preferir(false)).ok()).toBe(true);
  await page.reload();
  await solto.click();
  await expect(solto.locator("xpath=ancestor::tr")).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("complementary", { name: "Painel do documento" })).toBeHidden();
  expect((await preferir(true)).ok()).toBe(true);

  await page.getByRole("button", { name: "Filtros" }).click();
  await page.waitForTimeout(600);
  await page.screenshot({ path: "C:/Users/roque/AppData/Local/Temp/claude/s/113433869460/scratchpad/oc/explorador-filtros.png" });
  await page.getByRole("button", { name: "Pronto" }).click();

  await tabela.getByRole("button", { name: "Depto Explorador " + s, exact: true }).dblclick();
  await tabela.getByRole("button", { name: "Sem equipe", exact: true }).dblclick();
  await tabela.getByRole("button", { name: "Pessoa Explorador " + s, exact: true }).dblclick();
  await expect(page.getByText("Pasta vazia.")).toBeVisible();
  await page.goBack();
  await expect(tabela.getByRole("button", { name: "Pessoa Explorador " + s, exact: true })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollHeight - document.documentElement.clientHeight)).toBe(0);
});
