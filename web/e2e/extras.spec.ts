// Extras e avulsos contra o servidor real (F3, fatia 1): extra externo lançado → A pagar → 2 extras num PIX → Pagos →
// estorno → volta para A pagar. Pessoa, chave PIX e telefone são sintéticos (ADR 0016); o telefone é montado na execução.
import { type APIRequestContext, expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

const sufixo = () => `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
const telefone = (final: string) => ["(", "6", "7", ") ", "9", "8", "7", "6", "5", "-", final].join("");

async function postar<T>(request: APIRequestContext, base: string, caminho: string, corpo: unknown): Promise<T> {
  const r = await request.post(`${base}${caminho}`, { data: corpo, headers: { Origin: base, "Idempotency-Key": crypto.randomUUID() } });
  expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
  return (await r.json()) as T;
}

test("extra externo lançado → A pagar → 2 extras num PIX → Pagos → estornar → volta para A pagar", async ({ page, baseURL }) => {
  const base = baseURL!;
  const s = sufixo();
  const nome = `Externa ${s} Extras`;
  await page.setViewportSize({ width: 1400, height: 1000 });
  await entrarComoDirecao(page);

  await test.step("dois extras da mesma pessoa externa, lançados com valor", async () => {
    const tipos = await (await page.request.get(`${base}/api/v1/ocorrencia-tipos`)).json();
    const extra = (tipos as Array<{ id: string; efeito: string }>).find((t) => t.efeito === "extra")!;
    const dados = (data: string) => ({
      tipo_id: extra.id,
      inicio: data,
      extra: { modalidade: "externo_conhecido", valor_centavos: 16_000, valor_motivo: "Valor combinado (sintético)" },
    });
    const primeiro = await postar<{ pessoa_id: string }>(page.request, base, "/api/v1/ocorrencias", {
      ...dados("2026-12-08"),
      externo_novo: { nome, telefone: telefone("8642"), pix_chave: `chave-ficticia-${s}` },
    });
    await postar(page.request, base, "/api/v1/ocorrencias", { ...dados("2026-12-09"), pessoa_id: primeiro.pessoa_id });
  });

  const grupo = page.getByRole("listitem", { name: nome });
  await test.step("aparecem em A pagar, agrupados, com o total", async () => {
    await page.goto("/extras");
    await expect(page.getByRole("heading", { name: "Extras e avulsos" })).toBeVisible();
    await expect(grupo).toContainText("R$ 320,00");
    await expect(grupo.getByRole("checkbox", { name: /^Escolher o extra de/ })).toHaveCount(2);
  });

  await test.step("pagar os 2 num PIX", async () => {
    await grupo.getByRole("checkbox", { name: `Escolher todos de ${nome}` }).click();
    await expect(page.getByText("2 extras ·")).toBeVisible();
    await page.getByRole("button", { name: "Pagar", exact: true }).click();
    const dlg = page.getByRole("dialog", { name: `Pagar ${nome}` });
    await expect(dlg.getByRole("textbox", { name: "Data do PIX" })).not.toHaveValue("");
    await dlg.getByRole("button", { name: /^Pagar R\$\s320,00$/ }).click();
    await expect(page.getByText(new RegExp(`^R\\$\\s320,00 pagos a ${nome}\\.$`))).toBeVisible();
    await expect(grupo).toHaveCount(0);
  });

  await test.step("Pagos mostra o PIX; estornar devolve os extras para A pagar", async () => {
    await page.getByRole("radio", { name: "Pagos" }).click();
    await expect(grupo).toContainText("R$ 320,00");
    await grupo.getByRole("button", { name: "Estornar" }).click();
    const dlg = page.getByRole("dialog", { name: "Estornar pagamento" });
    await dlg.getByLabel("Motivo").fill("PIX devolvido (sintético)");
    await dlg.getByRole("button", { name: "Estornar" }).click();
    await expect(page.getByText("Estornado. Os extras voltaram para A pagar.")).toBeVisible();
    await expect(grupo).toHaveCount(0);
    await page.getByRole("radio", { name: "A pagar" }).click();
    await expect(grupo.getByRole("checkbox", { name: /^Escolher o extra de/ })).toHaveCount(2);
  });
});
