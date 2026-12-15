// D47 contra o servidor real: vínculo sem data de admissão aparece como "a confirmar" na lista, na ficha e em Benefícios
// do mês, sem quebrar nada. Pessoa sintética (ADR 0016).
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

test("pessoa sem data de admissão: a confirmar na lista, na ficha e em Benefícios", async ({ page, baseURL }) => {
  const s = `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
  const nome = `Semadmissao ${s} Sintética`;
  const erros: string[] = [];
  page.on("pageerror", (e) => erros.push(e.message));
  await page.setViewportSize({ width: 1500, height: 1000 });
  await entrarComoDirecao(page);
  const enviar = async (caminho: string, data: unknown) => {
    const r = await page.request.post(caminho, { data, headers: { Origin: baseURL!, "Idempotency-Key": crypto.randomUUID() } });
    expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
    return (await r.json()) as { id: string };
  };
  const cargo = await enviar("/api/v1/cargos", { nome: `Cuidadora Sem Admissão ${s}` });
  const pessoa = await enviar("/api/v1/pessoas", { nome, tipo: "clt", inicio: null, cargo_id: cargo.id, tipo_escala: "expediente_5x2", turno: "D" });

  await page.goto(`/pessoas/${pessoa.id}`);
  await expect(page.getByRole("region", { name: "Pendências" })).toContainText(/admiss/i);
  await expect(page.getByText("desde: a confirmar").first()).toBeVisible();
  await page.getByRole("tab", { name: "Vínculo e contrato" }).click();
  await expect(page.getByText("a confirmar").first()).toBeVisible();
  await page.getByRole("tab", { name: "Benefícios" }).click();
  await expect(page.getByRole("button", { name: "Mudar benefícios" })).toBeVisible();

  await page.goto("/beneficios?competencia=2026-09");
  await page.getByRole("button", { name: /^(Calcular|Recalcular)$/ }).click();
  await expect(page.getByText("Admissão a confirmar", { exact: true })).toBeVisible();
  await expect(page.getByRole("link", { name: nome }).first()).toBeVisible();
  expect(erros).toEqual([]);
});
