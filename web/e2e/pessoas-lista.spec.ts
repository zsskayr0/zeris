// Lista de Pessoas contra o servidor real: a tabela cabe na janela (sem rolagem horizontal da página) e a lista rola
// dentro do cartão, com o cabeçalho opaco colado no topo dele (1280×720 CSS = 1920×1080 com zoom de 150%). Dados sintéticos.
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

  for (const [largura, altura] of [[1366, 768], [1920, 1080], [1280, 720]]) {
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

    // O cartão é o contêiner de rolagem: rola até o meio e confere que o cabeçalho cola no topo do cartão, opaco, por
    // cima das linhas, sem faixa vazia acima nem linha aparecendo entre a borda e o cabeçalho.
    const cartao = tabela.locator("xpath=..");
    await expect.poll(() => cartao.evaluate((c) => c.scrollHeight > c.clientHeight), { message: `o cartão rola em ${largura}` }).toBe(true);
    await cartao.evaluate((c) => c.scrollTo(0, (c.scrollHeight - c.clientHeight) / 2));
    await expect.poll(() => cartao.evaluate((c) => c.scrollTop)).toBeGreaterThan(100);
    const medir = () =>
      tabela.locator("thead th").first().evaluate((th) => {
        const r = th.getBoundingClientRect();
        const c = th.closest("div")!.getBoundingClientRect();
        const fundo = getComputedStyle(th).backgroundColor;
        const no_meio = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
        const acima = document.elementFromPoint(r.left + r.width / 2, c.top + 1);
        return { fundo, vao: Math.abs(r.top - c.top), por_cima: !!no_meio?.closest("thead"), acima_e_cabecalho: !!acima?.closest("thead"), cabe: c.bottom <= window.innerHeight + 1, info: `${Math.round(c.top)}-${Math.round(c.bottom)} de ${window.innerHeight}, maxH ${th.closest("div")!.style.maxHeight}`, pagina: window.scrollY };
      });
    await expect.poll(async () => (await medir()).vao, { message: `o cabeçalho cola no topo do cartão em ${largura}` }).toBeLessThanOrEqual(1);
    const cab = await medir();
    expect(cab.fundo, "fundo do cabeçalho").not.toMatch(/rgba\(.*, 0\)$|transparent/);
    expect(cab.por_cima, "o cabeçalho fica por cima das linhas").toBe(true);
    expect(cab.acima_e_cabecalho, "nada entre a borda do cartão e o cabeçalho").toBe(true);
    expect(cab.cabe, `o cartão cabe na janela em ${largura}: ${cab.info}`).toBe(true);
    expect(cab.pagina, "a página não rola").toBe(0);
  }
});
