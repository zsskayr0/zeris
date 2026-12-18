// A janela da pessoa rola por dentro: cabeçalho fixo, corpo com barra, em tela baixa e no celular. Dados sintéticos.
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

async function pessoaComVinculos(page: import("@playwright/test").Page, baseURL: string) {
  const s = `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
  const enviar = async (caminho: string, data: unknown) => {
    const r = await page.request.post(caminho, { data, headers: { Origin: baseURL, "Idempotency-Key": crypto.randomUUID() } });
    expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
    return (await r.json()) as { id: string; vinculo_id: string };
  };
  const cargo = await enviar("/api/v1/cargos", { nome: `Cuidadora ${s}` });
  const p = await enviar("/api/v1/pessoas", { nome: `Rolagem ${s} Sintética`, tipo: "clt", inicio: "2015-02-01", cargo_id: cargo.id, tipo_escala: "expediente_5x2", turno: "D" });
  let v = p.vinculo_id;
  for (const [fim, volta] of [["2016-01-31", "2016-06-01"], ["2017-01-31", "2017-06-01"], ["2018-01-31", "2018-06-01"]]) {
    await enviar(`/api/v1/vinculos/${v}/desligar`, { data: fim });
    v = (await enviar(`/api/v1/pessoas/${p.id}/readmitir`, { tipo: "clt", inicio: volta, cargo_id: cargo.id, tipo_escala: "expediente_5x2", turno: "D" })).vinculo_id;
  }
  return p.id;
}

for (const [rotulo, largura, altura] of [["desktop largo", 2000, 840], ["desktop baixo", 1280, 700], ["celular", 390, 780]] as const) {
  test(`janela da pessoa rola até o fim (${rotulo})`, async ({ page, baseURL }) => {
    await page.setViewportSize({ width: 1500, height: 1000 });
    await entrarComoDirecao(page);
    const id = await pessoaComVinculos(page, baseURL!);
    await page.setViewportSize({ width: largura, height: altura });
    await page.goto(`/pessoas?p=${id}&ficha=vinculo`);
    const janela = page.getByRole("dialog", { name: "Ficha da pessoa" });
    await expect(janela.getByRole("region", { name: "Linha do tempo dos vínculos" })).toBeVisible();
    // Abre todos os vínculos para o conteúdo passar da altura.
    const fechados = janela.getByRole("button", { expanded: false, name: /º vínculo/ });
    while ((await fechados.count()) > 0) await fechados.first().click();
    const corpo = janela.locator("div.overflow-y-auto").first();
    const medidas = await corpo.evaluate((e) => ({ rolavel: e.scrollHeight > e.clientHeight, ate: e.getBoundingClientRect().bottom, vh: window.innerHeight }));
    expect(medidas.rolavel).toBe(true);
    expect(medidas.ate).toBeLessThanOrEqual(medidas.vh + 1);
    // Com a roda do mouse (a barra é escondida), como o usuário rola.
    const caixa = (await corpo.boundingBox())!;
    await page.mouse.move(caixa.x + caixa.width / 2, caixa.y + caixa.height / 2);
    await page.mouse.wheel(0, 200);
    await expect.poll(() => corpo.evaluate((e) => e.scrollTop)).toBeGreaterThan(0);
    await corpo.evaluate((e) => e.scrollTo(0, e.scrollHeight));
    const ultimo = corpo.locator("button:visible, a:visible").last();
    await expect(ultimo).toBeInViewport();
    // As abas grudam na borda de cima do corpo: nada do conteúdo aparece por cima delas.
    const folga = await corpo.evaluate((e) => (e.querySelector("[role=tablist]") as HTMLElement).getBoundingClientRect().top - e.getBoundingClientRect().top);
    expect(Math.abs(folga)).toBeLessThanOrEqual(1);
    // O cabeçalho da janela e as abas não saíram do lugar.
    await expect(janela.getByRole("tab", { name: "Vínculo e contrato" })).toBeInViewport();
    await expect(janela.getByRole("button", { name: "Fechar" })).toBeInViewport();
  });
}
