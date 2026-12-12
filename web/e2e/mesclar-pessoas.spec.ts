// Mesclar duplicado contra o servidor real (F1, fatia 4b): duas fichas da mesma pessoa fictícia, uma com o vínculo antigo
// já encerrado; com as duas selecionadas, a Direção mescla e quem abre a duplicada cai na que ficou (ADR 0016).
import { type APIRequestContext, expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

const sufixo = () => `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;

async function postar<T>(request: APIRequestContext, base: string, caminho: string, corpo: unknown, chave?: string): Promise<T> {
  const r = await request.post(`${base}${caminho}`, { data: corpo, headers: { Origin: base, ...(chave ? { "Idempotency-Key": chave } : {}) } });
  expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
  return (await r.json()) as T;
}

test("mesclar duplicado: lado a lado, motivo, e a duplicada leva à que ficou", async ({ page, baseURL }) => {
  const base = baseURL!;
  const s = sufixo();
  const antiga = `Duplo ${s} Silva`;
  const atual = `Duplo ${s} da Silva`;
  await page.setViewportSize({ width: 1600, height: 1000 });
  await entrarComoDirecao(page);

  const cargo = await postar<{ id: string }>(page.request, base, "/api/v1/cargos", { nome: `Auxiliar Mescla ${s}` });
  const nova = (nome: string, inicio: string, chave: string) =>
    postar<{ id: string; vinculo_id: string }>(page.request, base, "/api/v1/pessoas", { nome, tipo: "clt", inicio, cargo_id: cargo.id, tipo_escala: "expediente_5x2", turno: "D" }, chave);
  // A ficha antiga: admitida e desligada no ano passado, antes da atual (sem sobreposição, a mescla é permitida). Fica
  // depois de 1º de janeiro do ano passado, que pessoas.spec.ts usa como "visão vazia" no mesmo banco.
  const ano = new Date().getFullYear();
  const d = await nova(antiga, `${ano - 1}-02-03`, `e2e-mescla-${s}-d`);
  await postar(page.request, base, `/api/v1/vinculos/${d.vinculo_id}/desligar`, { data: `${ano - 1}-11-27`, motivo: "Pedido de demissão" });
  const a = await nova(atual, `${ano}-01-05`, `e2e-mescla-${s}-a`);

  await test.step("seleciona as duas e abre Mesclar", async () => {
    await page.goto(`/pessoas?visao=todos&busca=${encodeURIComponent(`Duplo ${s}`)}`);
    const tabela = page.getByRole("table", { name: "Pessoas" });
    await expect(tabela.getByRole("link")).toHaveCount(2);
    await tabela.getByRole("checkbox", { name: "Selecionar todas as 2 pessoas filtradas" }).click();
    await page.getByRole("toolbar", { name: "Ações para as pessoas selecionadas" }).getByRole("button", { name: "Mesclar…" }).click();
    await expect(page.getByRole("heading", { name: "Mesclar cadastros" })).toBeVisible();
    // A que fica é a atual; se a ordem da tabela pôs a antiga primeiro, troca.
    if (new URL(page.url()).searchParams.get("a") !== a.id) await page.getByRole("button", { name: "Trocar qual cadastro fica" }).click();
    await expect.poll(() => new URL(page.url()).searchParams.get("a")).toBe(a.id);
  });

  await test.step("escolhe o nome da que fica e confere o que passa", async () => {
    const nome = page.getByRole("radiogroup", { name: "Nome" });
    await nome.getByRole("radio", { name: new RegExp(atual) }).click();
    await expect(nome.getByRole("radio", { name: new RegExp(atual) })).toHaveAttribute("aria-checked", "true");
    await expect(page.getByRole("region", { name: "O que passa para o cadastro que fica" })).toContainText("1 vínculo");
  });

  await test.step("confirma com motivo e cai no perfil da que ficou", async () => {
    await page.getByRole("button", { name: "Mesclar…" }).click();
    const dlg = page.getByRole("dialog", { name: "Mesclar cadastros?" });
    await dlg.getByLabel("Motivo").fill("Cadastrada duas vezes na readmissão");
    await dlg.getByRole("button", { name: "Mesclar", exact: true }).click();
    await expect(page.getByText(`Cadastros mesclados: ${antiga} agora está em ${atual}.`)).toBeVisible();
    await expect(page).toHaveURL(new RegExp(`/pessoas/${a.id}$`));
    await expect(page.getByRole("heading", { level: 1 })).toHaveText(atual);
  });

  await test.step("abrir a duplicada leva à que ficou, com aviso; a lista tem uma só", async () => {
    await page.goto(`/pessoas/${d.id}`);
    await expect(page).toHaveURL(new RegExp(`/pessoas/${a.id}\\?mesclada=true$`));
    await expect(page.getByText("O cadastro que você abriu foi mesclado a este.")).toBeVisible();
    await page.goto(`/pessoas?visao=todos&busca=${encodeURIComponent(`Duplo ${s}`)}`);
    await expect(page.getByRole("table", { name: "Pessoas" }).getByRole("link")).toHaveCount(1);
  });
});
