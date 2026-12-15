// Quadro em tela cheia contra o servidor real, no build de produção: a sobreposição cobre a janela e o Esc sai.
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

test("Tela cheia do organograma ocupa a janela e o Esc sai", async ({ page, baseURL }) => {
  const s = `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
  await page.setViewportSize({ width: 1366, height: 768 });
  await entrarComoDirecao(page);
  const enviar = async (caminho: string, data: unknown) => {
    const r = await page.request.post(caminho, { data, headers: { Origin: baseURL!, "Idempotency-Key": crypto.randomUUID() } });
    expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
    return (await r.json()) as { id: string };
  };
  const cargo = await enviar("/api/v1/cargos", { nome: `Cuidadora TC ${s}` });
  await enviar("/api/v1/pessoas", { nome: `Cheia ${s} Sintética`, tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "expediente_5x2", turno: "D" });

  // O organograma tem o botão "Maximizar" na barra de zoom (é o que se espera achar); o "Tela cheia" do topo faz o mesmo.
  await page.goto("/pessoas?aba=quadro");
  await page.getByRole("radio", { name: "Organograma" }).click();
  await page.getByRole("button", { name: "Maximizar" }).click();
  const tela = page.getByRole("dialog", { name: "Quadro em tela cheia" });
  await expect(tela).toBeVisible();
  const caixa = await tela.boundingBox();
  expect(caixa).toMatchObject({ x: 0, y: 0, width: 1366, height: 768 });
  // Nada do app fica por cima: o ponto no meio da janela pertence à sobreposição.
  const dono = await page.evaluate(() => document.elementFromPoint(683, 400)?.closest('[role="dialog"]')?.getAttribute("aria-label"));
  expect(dono).toBe("Quadro em tela cheia");

  await page.getByRole("button", { name: "Restaurar" }).click();
  await expect(tela).toHaveCount(0);

  await page.getByRole("button", { name: "Tela cheia" }).click();
  await expect(tela).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(tela).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Tela cheia" })).toBeFocused();
});
