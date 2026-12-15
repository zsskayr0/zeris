// Painel da pessoa contra o servidor real: clicar na linha abre ao lado (tela larga) ou em gaveta (1280×720), sem a
// página rolar; o endereço guarda quem está aberto; "Abrir ficha" navega. Dados sintéticos.
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

test("clicar numa linha abre o painel e Abrir ficha navega", async ({ page, baseURL }) => {
  const s = `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
  await entrarComoDirecao(page);
  const enviar = async (caminho: string, data: unknown) => {
    const r = await page.request.post(caminho, { data, headers: { Origin: baseURL!, "Idempotency-Key": crypto.randomUUID() } });
    expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
    return (await r.json()) as { id: string };
  };
  const cargo = await enviar("/api/v1/cargos", { nome: `Cargo Painel ${s}` });
  const nome = `Pessoa Painel ${s}`;
  const { id } = await enviar("/api/v1/pessoas", { nome, tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "expediente_5x2", turno: "D" });

  const painel = page.getByRole("complementary", { name: "Resumo da pessoa" });
  const gaveta = page.getByRole("dialog", { name: "Resumo da pessoa" });
  const linha = page.getByRole("table", { name: "Pessoas" }).getByRole("link", { name: nome });
  // As animações de entrada duram menos de meio segundo.
  const semRolagem = () =>
    expect
      .poll(() => page.evaluate(() => [document.documentElement.scrollWidth - document.documentElement.clientWidth, document.documentElement.scrollHeight - document.documentElement.clientHeight]), { message: "a página não rola" })
      .toEqual([0, 0]);

  for (const [largura, altura] of [[1920, 1080], [1536, 864]]) {
    await page.setViewportSize({ width: largura!, height: altura! });
    await page.goto(`/pessoas?busca=${s}`);
    await linha.click();
    await expect(painel.getByRole("heading", { name: nome })).toBeVisible();
    await expect(painel.getByText(`Cargo Painel ${s}`)).toBeVisible();
    await expect(page).toHaveURL(new RegExp(`p=${id}`));
    const [t, p] = await Promise.all([page.getByRole("table", { name: "Pessoas" }).locator("xpath=..").boundingBox(), painel.boundingBox()]);
    expect(t!.x + t!.width, `a tabela não passa por baixo do painel em ${largura}`).toBeLessThanOrEqual(p!.x);
    const sobra = await page.getByRole("table", { name: "Pessoas" }).evaluate((e) => e.parentElement!.scrollWidth - e.parentElement!.clientWidth);
    expect(sobra, `a tabela cabe no que sobrou em ${largura}`).toBeLessThanOrEqual(0);
    await semRolagem();
    await page.keyboard.press("Escape");
    await expect(painel).toBeHidden();
  }

  await page.setViewportSize({ width: 1280, height: 720 });
  await linha.click();
  await expect(gaveta.getByRole("heading", { name: nome })).toBeVisible();
  await semRolagem();
  await page.reload();
  await expect(gaveta.getByRole("heading", { name: nome })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(gaveta).toBeHidden();
  await expect(page).not.toHaveURL(/[?&]p=/);

  await linha.click();
  await gaveta.getByRole("link", { name: "Abrir ficha" }).click();
  await expect(page).toHaveURL(new RegExp(`/pessoas/${id}`));
  await expect(page.getByRole("heading", { name: nome })).toBeVisible();
  await page.goBack();
  await expect(gaveta.getByRole("heading", { name: nome })).toBeVisible();
});
