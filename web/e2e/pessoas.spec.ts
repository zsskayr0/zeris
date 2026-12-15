// Fluxo crítico de pessoas (F1, fatia 1): criar pessoa → mudar o cargo a partir de uma data → ver a situação numa data passada.
// Roda contra o servidor real com banco vazio; nomes, cargos e senhas são sintéticos (ADR 0016).
import { expect, type Locator, type Page, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

const ANO = new Date().getFullYear() - 1;
const ADMISSAO = `05/01/${ANO}`;
const MUDANCA = `01/07/${ANO}`;
const VESPERA = `30/06/${ANO}`;
const PASSADO = `${ANO}-03-01`;

async function criarCargo(page: Page, nome: string) {
  await page.getByRole("button", { name: "Novo cargo" }).click();
  const dlg = page.getByRole("dialog", { name: "Novo cargo" });
  await dlg.getByRole("textbox", { name: "Nome" }).fill(nome);
  await dlg.getByRole("button", { name: "Criar cargo" }).click();
  // Dois cargos seguidos: o aviso do primeiro ainda pode estar na tela.
  await expect(page.getByText("Cargo criado.").last()).toBeVisible();
  await expect(dlg).toBeHidden();
}

/** Seletor próprio: o botão se chama "Rótulo: valor"; as opções abrem num balão. */
async function escolher(page: Page, onde: Locator, rotulo: string, opcao: string) {
  await onde.getByRole("button", { name: new RegExp(`^${rotulo}:`) }).click();
  await page.getByRole("option", { name: opcao }).click();
}

async function digitarData(campo: Locator, data: string) {
  await campo.click();
  await campo.press("ControlOrMeta+a");
  await campo.pressSequentially(data);
  await campo.press("Tab");
}

test("criar pessoa, mudar o cargo a partir de uma data e ver a situação no passado", async ({ page }) => {
  await entrarComoDirecao(page);

  await test.step("a Direção cadastra dois cargos em Configurações › Cargos", async () => {
    await page.goto("/pessoas?config=cargos");
    await expect(page.getByRole("dialog", { name: "Configurações" }).getByRole("heading", { name: "Cargos", exact: true })).toBeVisible();
    await criarCargo(page, "Auxiliar Sintético");
    await criarCargo(page, "Supervisor Sintético");
    await page.keyboard.press("Escape");
  });

  await test.step("cadastra a pessoa com admissão no ano passado", async () => {
    await page.goto("/pessoas?novo=true");
    const dlg = page.getByRole("dialog", { name: "Nova pessoa" });
    await dlg.getByRole("textbox", { name: "Nome" }).fill("Helena Fictícia");
    await digitarData(dlg.getByRole("textbox", { name: "Admissão" }), ADMISSAO);
    await escolher(page, dlg, "Cargo", "Auxiliar Sintético");
    await escolher(page, dlg, "Plantão", "Sem plantão");
    await dlg.getByRole("button", { name: "Cadastrar" }).click();
    await expect(page.getByText("Pessoa cadastrada.")).toBeVisible();
    await expect(page).toHaveURL(/\/pessoas\/[^/?]+/);
    await expect(page.getByRole("heading", { name: "Helena Fictícia" })).toBeVisible();
  });

  await test.step("muda o cargo a partir de 1º de julho: a linha anterior fecha na véspera", async () => {
    await page.getByRole("button", { name: "Mudar cargo" }).click();
    const balao = page.getByRole("dialog", { name: "Mudar cargo" });
    await escolher(page, balao, "Novo cargo", "Supervisor Sintético");
    await digitarData(balao.getByRole("textbox", { name: "A partir de" }), MUDANCA);
    await expect(balao.getByText(`O anterior valeu até ${VESPERA}.`)).toBeVisible();
    await balao.getByRole("button", { name: /Salvar/ }).click();
    await expect(page.getByText(`Cargo alterado a partir de ${MUDANCA}.`)).toBeVisible();
  });

  const tabela = page.getByRole("table", { name: "Pessoas" });
  const linha = tabela.getByRole("row").filter({ hasText: "Helena Fictícia" });

  await test.step("hoje a tabela mostra o cargo novo", async () => {
    await page.goto("/pessoas");
    await expect(linha).toContainText("Supervisor Sintético");
  });

  await test.step("em 1º de março do ano passado, mostra o cargo de então", async () => {
    await page.goto(`/pessoas?em=${PASSADO}`);
    await expect(page.getByRole("button", { name: `Situação em: 01/03/${ANO}` })).toBeVisible();
    await expect(linha).toContainText("Auxiliar Sintético");
    // Vista daquela data, a mudança de julho ainda estava por vir.
    await expect(linha).toContainText(/Mudança agendada: → Supervisor Sintético em 01\/07/);
  });

  await test.step("antes da admissão, a pessoa não está na equipe", async () => {
    await page.goto(`/pessoas?em=${ANO}-01-01`);
    // Outros testes deixam gente admitida antes: o que vale é esta pessoa não aparecer.
    await expect(page.getByRole("heading", { name: "Pessoas" })).toBeVisible();
    await expect(linha).toHaveCount(0);
  });
});
