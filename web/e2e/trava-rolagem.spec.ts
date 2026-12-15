// Com um modal aberto (Configurações), a página de trás não rola nem pula de lugar; ao fechar, volta a rolar.
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

test("Configurações aberta trava a rolagem da página de trás", async ({ page }) => {
  await page.setViewportSize({ width: 1366, height: 768 });
  await entrarComoDirecao(page);
  await page.goto("/pessoas");
  await expect(page.getByRole("heading", { name: "Pessoas", level: 1 })).toBeVisible();
  // Garante uma página que rola, qualquer que seja o banco.
  await page.evaluate(() => (document.body.style.minHeight = "4000px"));
  await page.waitForTimeout(600);
  const x0 = await page.getByRole("heading", { name: "Pessoas", level: 1 }).evaluate((h) => h.getBoundingClientRect().left);

  await page.getByRole("button", { name: /^Perfil de / }).click();
  await page.getByRole("menuitem", { name: "Configurações" }).click();
  const janela = page.getByRole("dialog", { name: "Configurações" });
  await expect(janela).toBeVisible();

  // A roda sobre o véu (fora da janela) e dentro dela: a página não anda.
  for (const [x, y] of [[8, 400], [683, 400]] as const) {
    await page.mouse.move(x, y);
    await page.mouse.wheel(0, 900);
    await page.waitForTimeout(250);
    expect(await page.evaluate(() => window.scrollY), `scrollY com a roda em ${x},${y}`).toBe(0);
  }
  // Sem pulo de layout: o título de trás continua no mesmo lugar.
  await page.waitForTimeout(600);
  const x1 = await page.getByRole("heading", { name: "Pessoas", level: 1 }).evaluate((h) => h.getBoundingClientRect().left);
  expect(Math.abs(x1 - x0), `x0=${x0} x1=${x1}`).toBeLessThanOrEqual(1);

  await page.keyboard.press("Escape");
  await expect(janela).toBeHidden();
  await expect.poll(() => page.evaluate(() => document.documentElement.style.overflow)).toBe("");
  // Sobre a barra lateral (fora do cartão da tabela, que rola por conta própria), a roda anda a página.
  await page.mouse.move(120, 650);
  await page.mouse.wheel(0, 900);
  await expect.poll(() => page.evaluate(() => window.scrollY)).toBeGreaterThan(100);
});
