// Alteração em lote contra o servidor real (F1, fatia 4b): 3 pessoas mudam de equipe a partir de uma data, com prévia
// que não grava, gravação e Desfazer. Pessoas e equipes fictícias, criadas na hora (ADR 0016).
import { type APIRequestContext, expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

const sufixo = () => `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;

async function criar<T>(request: APIRequestContext, base: string, caminho: string, corpo: unknown, chave?: string): Promise<T> {
  const r = await request.post(`${base}${caminho}`, { data: corpo, headers: { Origin: base, ...(chave ? { "Idempotency-Key": chave } : {}) } });
  expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
  return (await r.json()) as T;
}

type Linha = { id: string; nome: string; agendadas: Array<{ campo: string; a_partir_de: string; valor: string }> };

test("alterar a equipe de 3 pessoas a partir de uma data → prévia → gravar → desfazer", async ({ page, baseURL }) => {
  const base = baseURL!;
  const s = sufixo();
  const origem = `L${s}`.toUpperCase().slice(0, 8);
  const destino = `M${s}`.toUpperCase().slice(0, 8);
  const nomes = ["Alba", "Breno", "Cora"].map((n) => `${n} Lote ${s}`);
  await page.setViewportSize({ width: 1600, height: 1000 });
  await entrarComoDirecao(page);

  const equipe = (codigo: string, hora: string) =>
    criar<{ id: string }>(page.request, base, "/api/v1/equipes", {
      codigo,
      nome: null,
      turno: "D",
      hora_inicio: hora,
      hora_fim: hora.replace(/^07/, "19"),
      ancora: "2026-06-09",
      vigente_desde: "2026-01-01",
    });
  const de = await equipe(origem, "07:00");
  await equipe(destino, "07:30");
  const cargo = await criar<{ id: string }>(page.request, base, "/api/v1/cargos", { nome: `Cuidadora Lote ${s}` });
  for (const nome of nomes)
    await criar(
      page.request,
      base,
      "/api/v1/pessoas",
      { nome, tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "plantao_12x36", equipe_id: de.id },
      `e2e-lote-${s}-${nome.slice(0, 4)}`,
    );
  const agendadas = async () => {
    const r = await page.request.get(`${base}/api/v1/pessoas?visao=todos`, { headers: { Origin: base } });
    const todas = (await r.json()) as Linha[];
    return todas.filter((l) => nomes.includes(l.nome)).flatMap((l) => l.agendadas.filter((a) => a.campo === "escala"));
  };

  await test.step("seleciona as 3 (todas as filtradas) e abre Alterar campo", async () => {
    await page.goto(`/pessoas?busca=${encodeURIComponent(`Lote ${s}`)}`);
    const tabela = page.getByRole("table", { name: "Pessoas" });
    await expect(tabela.getByRole("link")).toHaveCount(3);
    await tabela.getByRole("checkbox", { name: "Selecionar todas as 3 pessoas filtradas" }).click();
    const barra = page.getByRole("toolbar", { name: "Ações para as pessoas selecionadas" });
    await expect(barra).toContainText("3 selecionadas");
    await barra.getByRole("button", { name: "Alterar campo…" }).click();
  });

  const dlg = page.getByRole("dialog", { name: "Alterar campo" });
  let data = "";
  await test.step("equipe nova a partir do 1º do próximo mês", async () => {
    await dlg.getByRole("button", { name: /^Campo/ }).click();
    await page.getByRole("option", { name: /^Plantão/ }).click();
    await dlg.getByRole("button", { name: /^Novo plantão/ }).click();
    await page.getByRole("option", { name: new RegExp(`^${destino}`) }).click();
    data = await dlg.getByRole("textbox", { name: "A partir de" }).inputValue();
    expect(data).toMatch(/^01\/\d{2}\/\d{4}$/);
    await dlg.getByRole("button", { name: "Ver prévia" }).click();
  });

  const prev = page.getByRole("dialog", { name: "Prévia das alterações" });
  await test.step("a prévia mostra as 3 mudando e não grava nada", async () => {
    await expect(prev).toContainText(`Mudança de plantão agendada para ${data}`);
    const tabela = prev.getByRole("table", { name: "Prévia" });
    for (const nome of nomes) {
      const linha = tabela.getByRole("row").filter({ hasText: nome });
      await expect(linha).toContainText(origem);
      await expect(linha).toContainText(destino);
      await expect(linha).toContainText("Muda");
    }
    expect(await agendadas()).toHaveLength(0);
  });

  await test.step("grava as 3 e a mudança fica agendada", async () => {
    await prev.getByRole("button", { name: "Gravar 3 alterações" }).click();
    const res = page.getByRole("dialog", { name: "Alterações gravadas" });
    await expect(res).toContainText("3 alterações gravadas");
    const ag = await agendadas();
    expect(ag).toHaveLength(3);
    expect(ag.every((a) => a.valor.includes(destino))).toBe(true);
    await res.getByRole("button", { name: "Concluir" }).click();
  });

  await test.step("Desfazer no aviso volta tudo", async () => {
    await expect(page.getByText("3 alterações gravadas.")).toBeVisible();
    await page.getByRole("button", { name: "Desfazer" }).click();
    await expect(page.getByText("Lote desfeito.")).toBeVisible();
    expect(await agendadas()).toHaveLength(0);
  });
});
