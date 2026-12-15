// Feriados (D50) contra o servidor real: o facultativo é só registro (selo), a troca rápida na linha muda o tipo e a
// UF da casa fica gravada em Configurações › Sistema. Dados sintéticos.
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

test("facultativo novo, troca rápida de tipo e UF da casa", async ({ page }) => {
  const s = `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
  const nome = `Facultativo ${s}`;
  await page.setViewportSize({ width: 1440, height: 900 });
  await entrarComoDirecao(page);

  await page.goto("/?config=feriados");
  const janela = page.getByRole("dialog", { name: "Configurações" });
  await expect(janela.getByText("Feriado tira o expediente e paga o plantão; facultativo é só registro.")).toBeVisible();
  const ano = Number((await janela.getByLabel("Ano").locator("span[aria-live]").textContent())!.trim());

  await janela.getByRole("button", { name: "Novo feriado" }).click();
  const dlg = page.getByRole("dialog", { name: "Novo feriado" });
  const data = dlg.getByRole("textbox", { name: "Data" });
  await data.fill(`20/11/${ano}`);
  await data.press("Tab");
  await dlg.getByRole("textbox", { name: "Nome" }).fill(nome);
  await dlg.getByRole("radio", { name: "Facultativo" }).click();
  await dlg.getByRole("radio", { name: "Nacional" }).click();
  await dlg.getByRole("textbox", { name: /^Fonte/ }).fill("Ato sintético");
  await dlg.getByRole("button", { name: "Cadastrar feriado" }).click();

  const linha = janela.getByRole("button", { name: new RegExp(`^Editar ${nome}`) });
  await expect(linha).toContainText("facultativo");
  await expect(linha).toContainText("Ato sintético");
  const lista = async () => ((await (await page.request.get(`/api/v1/feriados?ano=${ano}`)).json()) as Array<{ nome: string; tipo: string }>).find((f) => f.nome === nome);
  expect((await lista())?.tipo).toBe("facultativo");

  // Troca rápida na linha: vira feriado (e o selo some).
  await janela.getByRole("radiogroup", { name: `Tipo de ${nome}` }).getByRole("radio", { name: "Feriado" }).click();
  await expect(linha).not.toContainText("facultativo");
  expect((await lista())?.tipo).toBe("feriado");

  // Local da casa.
  await page.goto("/?config=sistema");
  await janela.getByRole("button", { name: /^UF/ }).click();
  await page.getByRole("option", { name: "SP", exact: true }).click();
  await expect(janela.getByText("Local da instituição salvo.")).toBeVisible();
  const local = (await (await page.request.get("/api/v1/instituicao/local")).json()) as { uf?: string };
  expect(local.uf).toBe("SP");
  await expect(janela.getByText("Versão do ZERIS")).toBeVisible();
  await expect(janela.getByText("Instalado em")).toBeVisible();
});
