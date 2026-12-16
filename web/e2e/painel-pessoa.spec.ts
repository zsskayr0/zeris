// Janela da pessoa contra o servidor real: clicar na linha abre uma janela flutuante em qualquer largura, sem a
// página rolar; a tabela ocupa a largura toda; o endereço guarda quem está aberto; "Abrir ficha" navega. Dados sintéticos.
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

test("clicar numa linha abre a janela e Abrir ficha navega", async ({ page, baseURL }) => {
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

  const janela = page.getByRole("dialog", { name: "Resumo da pessoa" });
  const linha = page.getByRole("table", { name: "Pessoas" }).getByRole("link", { name: nome });
  // As animações de entrada duram menos de meio segundo.
  const semRolagem = () =>
    expect
      .poll(() => page.evaluate(() => [document.documentElement.scrollWidth - document.documentElement.clientWidth, document.documentElement.scrollHeight - document.documentElement.clientHeight]), { message: "a página não rola" })
      .toEqual([0, 0]);

  for (const [largura, altura] of [[2560, 1080], [1920, 1080], [1280, 720]]) {
    await page.setViewportSize({ width: largura!, height: altura! });
    await page.goto(`/pessoas?busca=${s}`);
    const tabela = page.getByRole("table", { name: "Pessoas" }).locator("xpath=..");
    await expect(linha).toBeVisible();
    // Espera a animação de entrada da tela assentar antes de medir.
    await page.waitForTimeout(700);
    const t = (await tabela.boundingBox())!;
    expect(largura! - (t.x + t.width), `a tabela vai até a borda em ${largura}`).toBeLessThanOrEqual(48);
    await linha.click();
    await expect(janela.getByRole("heading", { name: nome })).toBeVisible();
    await expect(janela.getByText(`Cargo Painel ${s}`)).toBeVisible();
    await expect(page).toHaveURL(new RegExp(`p=${id}`));
    await semRolagem();
    // Flutua no meio da tela, sem empurrar a tabela.
    await expect
      .poll(async () => {
        const j = (await janela.boundingBox())!;
        return Math.abs(j.x - (largura! - j.x - j.width));
      })
      .toBeLessThanOrEqual(2);
    expect((await tabela.boundingBox())!.width).toBe(t.width);
    await page.reload();
    await expect(janela.getByRole("heading", { name: nome })).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(janela).toBeHidden();
    await expect(page).not.toHaveURL(/[?&]p=/);
  }

  await linha.click();
  await janela.getByRole("link", { name: "Abrir ficha" }).click();
  await expect(page).toHaveURL(new RegExp(`/pessoas/${id}`));
  await expect(page.getByRole("heading", { name: nome })).toBeVisible();
  await page.goBack();
  await expect(janela.getByRole("heading", { name: nome })).toBeVisible();
});
