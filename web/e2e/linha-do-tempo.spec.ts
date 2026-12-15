// Linha do tempo contra o servidor real: a tela de todos e a da pessoa. Dados sintéticos.
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

test("a admissão aparece na linha do tempo da pessoa e na de todos", async ({ page, baseURL }) => {
  const s = `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
  await entrarComoDirecao(page);
  const enviar = async (caminho: string, data: unknown) => {
    const r = await page.request.post(caminho, { data, headers: { Origin: baseURL!, "Idempotency-Key": crypto.randomUUID() } });
    expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
    return (await r.json()) as { id: string };
  };
  const cargo = await enviar("/api/v1/cargos", { nome: `Cuidadora LT ${s}` });
  const pessoa = await enviar("/api/v1/pessoas", { nome: `Trajeto ${s} Sintética`, tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "expediente_5x2", turno: "D" });

  await page.goto(`/pessoas/${pessoa.id}?aba=historico`);
  await page.getByRole("radio", { name: "Linha do tempo" }).click();
  await expect(page.getByRole("region", { name: "2026" })).toContainText("Admissão");

  await page.goto("/linha-do-tempo");
  await expect(page.getByRole("link", { name: new RegExp(`Trajeto ${s}`) }).first()).toBeVisible();
});
