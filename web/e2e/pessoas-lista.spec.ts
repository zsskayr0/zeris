// Lista de Pessoas contra o servidor real: a tabela cabe na janela (sem rolagem horizontal da página) e o cabeçalho
// fixo é opaco, encosta na barra do topo e fica por cima das linhas quando a lista rola. Dados sintéticos.
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

test("a lista de Pessoas cabe em 1366 e 1920 e o cabeçalho fixo é opaco ao rolar", async ({ page, baseURL }) => {
  test.setTimeout(180_000);
  const s = `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
  await entrarComoDirecao(page);
  const enviar = async (caminho: string, data: unknown) => {
    const r = await page.request.post(caminho, { data, headers: { Origin: baseURL!, "Idempotency-Key": crypto.randomUUID() } });
    expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
    return (await r.json()) as { id: string };
  };
  const cargo = await enviar("/api/v1/cargos", { nome: `Cuidadora de Idosos com Nome Bem Comprido ${s}` });
  for (let i = 0; i < 40; i++) {
    await enviar("/api/v1/pessoas", { nome: `Pessoa Lista ${s} Com Sobrenome Longo ${i}`, tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "expediente_5x2", turno: "D" });
  }

  for (const [largura, altura] of [[1366, 768], [1920, 1080]]) {
    await page.setViewportSize({ width: largura!, height: altura! });
    await page.goto("/pessoas");
    const tabela = page.getByRole("table", { name: "Pessoas" });
    await expect(tabela.locator("tbody a[data-linha]").nth(10)).toBeVisible();
    const larguras = await page.evaluate(() => ({ pagina: document.documentElement.scrollWidth, janela: window.innerWidth }));
    expect(larguras.pagina, `rolagem horizontal da página em ${largura}`).toBeLessThanOrEqual(larguras.janela);
    // A última coluna aparece inteira dentro do cartão.
    const dentro = await tabela.evaluate((t) => {
      const cartao = t.parentElement!.getBoundingClientRect();
      const ultima = [...t.querySelectorAll("thead th")].filter((c) => c.textContent?.trim()).at(-1)!.getBoundingClientRect();
      return ultima.right <= cartao.right + 1;
    });
    expect(dentro, `coluna Telefone dentro do cartão em ${largura}`).toBe(true);

    await page.evaluate(() => window.scrollTo(0, 600));
    await expect.poll(() => page.evaluate(() => window.scrollY)).toBeGreaterThan(100);
    const medir = () =>
      tabela.locator("thead th").first().evaluate((th) => {
      const r = th.getBoundingClientRect();
      const topo = document.querySelector("header.sticky")!.getBoundingClientRect().bottom;
      const fundo = getComputedStyle(th).backgroundColor;
      const no_meio = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
      return { fundo, topo, rtop: r.top, vao: Math.abs(r.top - topo), por_cima: !!no_meio?.closest("thead") };
    });
    // A rolagem e a animação de entrada das linhas assentam em instantes: espera o vão estabilizar.
    await expect.poll(async () => (await medir()).vao, { message: `o cabeçalho encosta na barra do topo em ${largura}` }).toBeLessThanOrEqual(1);
    const cab = await medir();
    expect(cab.fundo, "fundo do cabeçalho").not.toMatch(/rgba\(.*, 0\)$|transparent/);
    expect(cab.por_cima, "o cabeçalho fica por cima das linhas").toBe(true);
  }
});
