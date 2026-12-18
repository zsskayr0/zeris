// Ocorrências contra o servidor real (F2): lançar pelo popup e o extra de emergência com pessoa nova
// inline. Equipe, pessoas e telefones são sintéticos (ADR 0016); o telefone é montado na execução. Sem valores de VA/VT.
import { type APIRequestContext, expect, type Locator, type Page, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

const sufixo = () => `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
const telefone = (final: string) => ["(", "6", "7", ") ", "9", "8", "7", "6", "5", "-", final].join("");

async function postar<T>(request: APIRequestContext, base: string, caminho: string, corpo: unknown, chave?: string): Promise<T> {
  const r = await request.post(`${base}${caminho}`, { data: corpo, headers: { Origin: base, ...(chave ? { "Idempotency-Key": chave } : {}) } });
  expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
  return (await r.json()) as T;
}

async function abrirNovo(page: Page) {
  await page.getByRole("button", { name: "Nova ocorrência" }).click();
  const dlg = page.getByRole("dialog", { name: "Nova ocorrência" });
  await expect(dlg).toBeVisible();
  return dlg;
}
/** O combobox de pessoa já tem o foco do teclado aqui? Não: clica nele e digita. */
async function escolherPessoaNoPopup(page: Page, dlg: Locator, nome: string) {
  const campo = dlg.getByRole("combobox", { name: "Pessoa" });
  await campo.fill("");
  await campo.pressSequentially(nome);
  // A pessoa da casa vem antes de "+ Nova pessoa externa" (que só aparece quando a busca do nome inteiro voltou).
  await expect(page.getByRole("option").first()).toContainText(nome);
  await page.getByRole("option").first().click();
}
async function preencherData(dlg: Locator, rotulo: string, texto: string) {
  const campo = dlg.getByRole("textbox", { name: rotulo });
  await campo.fill(texto);
  await campo.press("Tab");
}

test("lançar atestado de 3 plantões cruzando o mês só com teclado", async ({ page, baseURL }) => {
  const base = baseURL!;
  const s = sufixo();
  const nome = `Plantonista ${s} Sintética`;
  await page.setViewportSize({ width: 1600, height: 1000 });
  await entrarComoDirecao(page);

  await test.step("uma plantonista 12x36 com plantão em 28/11, 30/11 e 02/12", async () => {
    const equipe = await postar<{ id: string }>(page.request, base, "/api/v1/equipes", {
      codigo: `O${s}`.toUpperCase().slice(0, 8),
      nome: `Diurna Ocorrências ${s}`,
      turno: "D",
      hora_inicio: "07:00",
      hora_fim: "19:00",
      ancora: "2026-11-02",
      vigente_desde: "2026-01-01",
    });
    const cargo = await postar<{ id: string }>(page.request, base, "/api/v1/cargos", { nome: `Cuidadora Ocorrências ${s}` });
    await postar(
      page.request,
      base,
      "/api/v1/pessoas",
      { nome, telefone: telefone("2468"), tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "plantao_12x36", equipe_id: equipe.id },
      `e2e-oc-${s}`,
    );
  });

  await test.step("popup: pessoa, tipo, início e até, com a prévia antes de lançar", async () => {
    await page.goto("/ocorrencias?competencia=2026-11");
    await expect(page.getByRole("heading", { name: "Ocorrências de nov/2026" })).toBeAttached();
    const dlg = await abrirNovo(page);
    await escolherPessoaNoPopup(page, dlg, nome);
    await dlg.getByRole("button", { name: /^Tipo/ }).click();
    await page.getByRole("option", { name: "Atestado", exact: true }).click();
    await preencherData(dlg, "Início", "28/11/2026");
    await preencherData(dlg, "Até (opcional)", "02/12/2026");
    await expect(dlg).toContainText("3 plantões: 28, 30/11, 02/12");
    await expect(dlg).toContainText("nov: 2 · dez: 1");
    await dlg.getByRole("button", { name: "Lançar", exact: true }).click();
  });

  await test.step("o item entra na lista do dia, com o impacto; o popup fecha", async () => {
    await expect(page.getByText("Ocorrência lançada.")).toBeVisible();
    await expect(page.getByRole("dialog", { name: "Nova ocorrência" })).toBeHidden();
    const item = page.getByRole("button", { name: new RegExp(`^Atestado de ${nome}, 28/11`) });
    await expect(item).toBeVisible();
    await expect(item.locator("xpath=..")).toContainText("nov: 2 · dez: 1");
  });
});

test("extra externo de emergência com pessoa nova inline", async ({ page, baseURL }) => {
  const s = sufixo();
  const nome = `Externa ${s} Emergência`;
  await page.setViewportSize({ width: 1600, height: 1000 });
  await entrarComoDirecao(page);

  await page.goto("/ocorrencias?competencia=2026-12");
  const dlg = await abrirNovo(page);
  await preencherData(dlg, "Início", "10/12/2026");
  await dlg.getByRole("combobox", { name: "Pessoa" }).pressSequentially(nome);
  await page.getByRole("option", { name: `Nova pessoa externa: ${nome}` }).click();

  const extra = dlg.getByRole("group", { name: "Dados do extra" });
  await expect(dlg.getByRole("button", { name: /^Tipo/ })).toContainText("Extra");
  await expect(extra.getByRole("radio", { name: "Emergência" })).toHaveAttribute("aria-checked", "true");
  // O padrão vem do parâmetro vigente; mudar o valor pede o motivo.
  await expect(extra.getByLabel("Valor (PIX)")).not.toHaveValue("");
  await dlg.getByRole("group", { name: "Nova pessoa externa" }).getByLabel("Telefone").fill(telefone("1357"));
  await dlg.getByRole("group", { name: "Nova pessoa externa" }).getByLabel("Chave PIX").fill(`chave-ficticia-${s}`);
  await extra.getByLabel("Valor (PIX)").fill("R$ 210,00");
  await dlg.getByRole("button", { name: "Lançar", exact: true }).click();
  await expect(dlg.getByText(/O valor é diferente do padrão: informe o motivo\./).first()).toBeVisible();
  await extra.getByLabel("Motivo do valor diferente").fill("Chamado de madrugada");
  await dlg.getByRole("button", { name: "Lançar", exact: true }).click();

  await expect(page.getByText("Ocorrência lançada.")).toBeVisible();
  // Externos ficam fora do padrão (Ativos): o aviso diz, e o segmento Externos mostra.
  await expect(page.getByRole("status").filter({ hasText: "fora do filtro Ativos" })).toBeVisible();
  await page.getByRole("radio", { name: "Externos" }).click();
  const item = page.getByRole("button", { name: new RegExp(`^Extra de ${nome}`) });
  await expect(item.locator("xpath=..")).toContainText("Emergência · R$ 210,00 · a pagar");

  // A pessoa nova ficou cadastrada como externa e aparece nas sugestões da próxima linha.
  const r = await page.request.get(`${baseURL}/api/v1/ocorrencias/sugestoes?texto=${encodeURIComponent(nome)}&data=2026-12-10`);
  expect(r.ok()).toBe(true);
  expect(((await r.json()) as Array<{ nome: string; tipo_vinculo: string }>).find((p) => p.nome === nome)?.tipo_vinculo).toBe("externo_extra");
});

test("colar 5 linhas com 1 nome desconhecido", async ({ page, baseURL }) => {
  const base = baseURL!;
  const s = sufixo();
  const [ana, bia] = [`Colagem${s} Ana Silva`, `Colagem${s} Bia Souza`];
  await page.setViewportSize({ width: 1600, height: 1000 });
  await entrarComoDirecao(page);
  const cargo = await postar<{ id: string }>(page.request, base, "/api/v1/cargos", { nome: `Auxiliar Colagem ${s}` });
  for (const [i, nome] of [ana, bia].entries())
    await postar(page.request, base, "/api/v1/pessoas", { nome, tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "expediente_5x2", turno: "D" }, `e2e-col-${s}-${i}`);

  await page.goto("/ocorrencias?competencia=2026-10");
  await expect(page.getByRole("heading", { name: "Ocorrências de out/2026" })).toBeAttached();
  const lista = page.getByRole("main");
  await page.getByRole("button", { name: "Colar linhas" }).click();
  const dlg = page.getByRole("dialog", { name: "Colar linhas" });
  // Uma linha com o sobrenome errado: fica em vermelho, com a sugestão da pessoa certa.
  await dlg.getByLabel("Linhas").fill(
    [`05/10\t${ana}\tF`, `06/10\t${bia}\tAnotação\t\tTrocou de plantão`, `07/10\t${ana}\tN`, `08/10\tColagem${s} Bia Sousa\tF`, `09/10\t${bia}\tFalta`].join("\n"),
  );
  await dlg.getByRole("button", { name: "Ver prévia de 5 linhas" }).click();
  const previa = dlg.getByRole("table", { name: "Prévia das linhas coladas" });
  await expect(dlg.getByText(/1 linha precisa de correção/)).toBeVisible();
  await expect(dlg.getByRole("button", { name: "Gravar 5 linhas" })).toBeDisabled();
  await previa.getByRole("button", { name: bia }).click();
  await expect(dlg.getByText("Tudo certo. Ou grava tudo, ou nada.")).toBeVisible();
  await dlg.getByRole("button", { name: "Gravar 5 linhas" }).click();

  await expect(page.getByText("5 ocorrências lançadas.")).toBeVisible();
  await expect(lista.getByRole("listitem").filter({ hasText: `Colagem${s}` })).toHaveCount(5);
  await page.getByRole("button", { name: "Desfazer" }).click();
  await expect(page.getByText("Colagem desfeita.")).toBeVisible();
  await expect(lista.getByRole("listitem").filter({ hasText: `Colagem${s}` })).toHaveCount(0);
});

test("clicar na ocorrência abre o detalhe, filtra pela pessoa e abre a janela dela; no celular, folha de baixo", async ({ page, baseURL }) => {
  const base = baseURL!;
  const s = sufixo();
  const [ana, bia] = [`Detalhe${s} Ana Silva`, `Detalhe${s} Bia Souza`];
  await entrarComoDirecao(page);
  const cargo = await postar<{ id: string }>(page.request, base, "/api/v1/cargos", { nome: `Auxiliar Detalhe ${s}` });
  const pessoas: Record<string, string> = {};
  for (const [i, nome] of [ana, bia].entries())
    pessoas[nome] = (await postar<{ id: string }>(page.request, base, "/api/v1/pessoas", { nome, tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "expediente_5x2", turno: "D" }, `e2e-detalhe-p${i}-${s}`)).id;
  const falta = (await (await page.request.get(`${base}/api/v1/ocorrencia-tipos`)).json() as Array<{ id: string; nome: string }>).find((t) => t.nome === "Falta")!;
  for (const [i, nome] of [ana, bia].entries())
    await postar(page.request, base, "/api/v1/ocorrencias", { pessoa_id: pessoas[nome], tipo_id: falta.id, inicio: `2026-11-1${i + 2}`, fim: null, observacao: null }, `e2e-detalhe-oc-${i}-${s}`);

  await page.setViewportSize({ width: 1600, height: 1000 });
  await page.goto("/ocorrencias?competencia=2026-11");
  await test.step("o clique abre o detalhe, não a edição", async () => {
    await page.getByRole("button", { name: new RegExp(`^Falta de ${ana}, `) }).click();
    const det = page.getByRole("dialog", { name: "Detalhe da ocorrência" });
    await expect(det).toContainText(ana);
    await expect(det).toContainText("Lançada aqui");
    await expect(page.getByRole("dialog", { name: "Ocorrência", exact: true })).toBeHidden();
    await det.getByRole("button", { name: "Ver pessoa" }).click();
    await expect(page.getByRole("dialog", { name: "Ficha da pessoa" })).toContainText(ana);
    await expect(page).toHaveURL(/\/ocorrencias\?.*p=/);
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog", { name: "Ficha da pessoa" })).toBeHidden();
  });
  await test.step("Ocorrências de [nome] filtra pela pessoa e o chip tira o filtro", async () => {
    await page.getByRole("button", { name: new RegExp(`^Falta de ${ana}, `) }).click();
    await page.getByRole("dialog", { name: "Detalhe da ocorrência" }).getByRole("button", { name: /^Ocorrências de / }).click();
    await expect(page).toHaveURL(new RegExp(`pessoa=${pessoas[ana]}`));
    await expect(page.getByText("Pessoa é")).toBeVisible();
    await expect(page.getByRole("button", { name: new RegExp(`^Falta de ${bia}, `) })).toHaveCount(0);
    await page.getByRole("button", { name: "Tirar o filtro Pessoa" }).click();
    await expect(page.getByRole("button", { name: new RegExp(`^Falta de ${bia}, `) })).toBeVisible();
  });
  await test.step("no celular, o toque abre a folha de detalhe", async () => {
    await page.setViewportSize({ width: 390, height: 800 });
    await page.goto("/ocorrencias?competencia=2026-11");
    await page.getByRole("button", { name: new RegExp(`^Falta de ${bia}, `) }).click();
    const det = page.getByRole("dialog", { name: "Detalhe da ocorrência" });
    await expect(det).toContainText(bia);
    const caixa = (await det.boundingBox())!;
    expect(caixa.y + caixa.height).toBeGreaterThan(780);
    const larguras = await page.evaluate(() => ({ pagina: document.documentElement.scrollWidth, janela: window.innerWidth }));
    expect(larguras.pagina).toBeLessThanOrEqual(larguras.janela);
  });
});

test("vista Mês: trocar para Mês, abrir um chip, ver Por pessoa e o celular", async ({ page, baseURL }) => {
  const base = baseURL!;
  const s = sufixo();
  const nome = `Mensal${s} Ana Silva`;
  await entrarComoDirecao(page);
  const cargo = await postar<{ id: string }>(page.request, base, "/api/v1/cargos", { nome: `Auxiliar Mensal ${s}` });
  const { id } = await postar<{ id: string }>(page.request, base, "/api/v1/pessoas", { nome, tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "expediente_5x2", turno: "D" }, `e2e-mensal-p-${s}`);
  const falta = ((await (await page.request.get(`${base}/api/v1/ocorrencia-tipos`)).json()) as Array<{ id: string; nome: string }>).find((t) => t.nome === "Falta")!;
  await postar(page.request, base, "/api/v1/ocorrencias", { pessoa_id: id, tipo_id: falta.id, inicio: "2026-11-12", fim: null, observacao: null }, `e2e-mensal-oc-${s}`);

  await page.setViewportSize({ width: 1600, height: 1000 });
  await page.goto("/ocorrencias?competencia=2026-11");
  await page.getByRole("radio", { name: "Mês", exact: true }).click();
  await expect(page).toHaveURL(/vista=mes/);
  const cal = page.getByRole("grid", { name: "Calendário do mês" });
  await cal.getByRole("button", { name: `Falta de ${nome}, 12/11` }).click();
  await expect(page.getByRole("dialog", { name: "Detalhe da ocorrência" })).toContainText(nome);
  await page.keyboard.press("Escape");
  await page.getByRole("radio", { name: "Por pessoa" }).click();
  const tabela = page.getByRole("table", { name: "Ocorrências por pessoa" });
  await expect(tabela.getByRole("row", { name: new RegExp(nome) })).toBeVisible();
  await expect(tabela.getByRole("button", { name: `Falta de ${nome}, 12/11` })).toBeVisible();
  await expect(page.getByRole("list", { name: "Legenda" }).or(page.getByRole("term").first())).toBeVisible();

  await page.setViewportSize({ width: 375, height: 800 });
  await page.goto("/ocorrencias?competencia=2026-11&vista=mes");
  await page.getByRole("button", { name: /^qui, 12\/11, \d+ ocorrência/ }).click();
  await page.getByRole("button", { name: `Falta de ${nome}, 12/11` }).click();
  await expect(page.getByRole("dialog", { name: "Detalhe da ocorrência" })).toContainText(nome);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
});
