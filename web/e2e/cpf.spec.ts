// Correção do CPF na ficha, contra o servidor real: põe, troca e apaga. Pessoa e CPF sintéticos (ADR 0016).
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

/** CPF montado na hora: o repositório não leva CPF escrito. */
function cpfSintetico(): string {
  let d = String(100_000_000 + Math.floor(Math.random() * 899_999_999));
  for (const n of [9, 10]) {
    const resto = ([...d].reduce((t, x, i) => t + Number(x) * (n + 1 - i), 0) * 10) % 11;
    d += String(resto === 10 ? 0 : resto);
  }
  return d;
}

test("adicionar, corrigir e apagar o CPF", async ({ page, baseURL }) => {
  const s = `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
  await entrarComoDirecao(page);
  const enviar = async (caminho: string, data: unknown) => {
    const r = await page.request.post(caminho, { data, headers: { Origin: baseURL!, "Idempotency-Key": crypto.randomUUID() } });
    expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
    return (await r.json()) as { id: string };
  };
  const cargo = await enviar("/api/v1/cargos", { nome: `Cuidadora CPF ${s}` });
  const pessoa = await enviar("/api/v1/pessoas", { nome: `Correcao ${s} Sintética`, tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "expediente_5x2", turno: "D" });
  await page.goto(`/pessoas/${pessoa.id}?aba=pessoais`);

  const salvar = async (botao: string, valor: string) => {
    await page.getByRole("button", { name: botao }).click();
    const dlg = page.getByRole("dialog", { name: "CPF" });
    await dlg.getByLabel("CPF novo").fill(valor);
    await dlg.getByRole("button", { name: "Salvar" }).click();
    await expect(dlg).toHaveCount(0);
  };
  const primeiro = cpfSintetico();
  await salvar("Adicionar CPF", primeiro);
  await expect(page.getByText(`•••.•••.•••-${primeiro.slice(9)}`)).toBeVisible();
  const segundo = cpfSintetico();
  await salvar("Corrigir CPF", segundo);
  await page.getByRole("button", { name: "Revelar", exact: true }).first().click();
  await expect(page.getByText(`${segundo.slice(0, 3)}.${segundo.slice(3, 6)}.${segundo.slice(6, 9)}-${segundo.slice(9)}`)).toBeVisible();
  await salvar("Corrigir CPF", "");
  await expect(page.getByRole("button", { name: "Adicionar CPF" })).toBeVisible();
});
