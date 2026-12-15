// Linha do tempo contra o servidor real: a tela de todos e a da pessoa. Dados sintéticos.
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

test("a admissão aparece na linha do tempo da pessoa e na de todos", async ({ page, baseURL }) => {
  const s = `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
  await entrarComoDirecao(page);
  const enviar = async (caminho: string, data: unknown) => {
    const r = await page.request.post(caminho, { data, headers: { Origin: baseURL!, "Idempotency-Key": crypto.randomUUID() } });
    expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
    return (await r.json()) as { id: string };
  };
  const cargo = await enviar("/api/v1/cargos", { nome: `Cuidadora LT ${s}` });
  const pessoa = await enviar("/api/v1/pessoas", { nome: `Trajeto ${s} Sintética`, tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "expediente_5x2", turno: "D" });

  await page.goto(`/pessoas/${pessoa.id}?aba=historico`);
  await page.getByRole("radio", { name: "Linha do tempo" }).click();
  // O gráfico é o padrão: a faixa do cargo aparece; a lista é a segunda visão.
  await expect(page.getByRole("img", { name: new RegExp(`Cargo · Cuidadora LT ${s}`) })).toBeVisible();
  await page.getByRole("radio", { name: "Lista" }).click();
  await expect(page.getByRole("region", { name: "2026" })).toContainText("Admissão");

  await page.setViewportSize({ width: 1366, height: 768 });
  await page.goto("/linha-do-tempo");
  const grafico = page.getByRole("group", { name: "Linha do tempo em gráfico" });
  await expect(grafico.getByRole("link", { name: new RegExp(`Trajeto ${s}`) })).toBeVisible();
  const faixa = grafico.getByRole("img", { name: new RegExp(`Cargo · Cuidadora LT ${s}`) });
  await expect(faixa).toBeVisible();

  // Tooltip com as datas exatas ao passar o mouse.
  await faixa.hover();
  await expect(page.getByRole("tooltip")).toContainText("05/01/26, até hoje");

  // Zoom pelos botões e arrastar para navegar.
  await page.getByRole("button", { name: "Aproximar" }).click();
  await expect(page.getByText("Trimestre", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Aproximar" }).click();
  await expect(page.getByText("Mês", { exact: true })).toBeVisible();
  const antes = await grafico.evaluate((el) => el.scrollLeft);
  const caixa = (await grafico.boundingBox())!;
  await page.mouse.move(caixa.x + 400, caixa.y + 70);
  await page.mouse.down();
  await page.mouse.move(caixa.x + 700, caixa.y + 70, { steps: 6 });
  await page.mouse.up();
  expect(await grafico.evaluate((el) => el.scrollLeft)).toBeLessThan(antes);

  // A lista é a segunda visão; o filtro de pessoa vale nas duas.
  await page.getByRole("radio", { name: "Lista" }).click();
  await expect(page.getByRole("link", { name: new RegExp(`Trajeto ${s}`) }).first()).toBeVisible();
});
