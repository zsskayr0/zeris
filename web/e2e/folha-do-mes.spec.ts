// Folha do mês contra o servidor real (F3; D44): aprovar a competência → abrir a folha → copiar as datas das
// faltas e uma coluna → marcar "lançado" → enviar, retificar e conferir o Complemento.
// Pessoa sintética (ADR 0016).
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

test("aprovar → Folha do mês → copiar → marcar lançado → Complemento", async ({ page, context, baseURL }) => {
  const s = `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
  const nome = `Folha ${s} Sintética`;
  const maiusculas = nome.toLocaleUpperCase("pt-BR");
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.setViewportSize({ width: 1500, height: 1000 });
  await entrarComoDirecao(page);
  const enviar = async (caminho: string, data: unknown) => {
    const r = await page.request.post(caminho, { data, headers: { Origin: baseURL!, "Idempotency-Key": crypto.randomUUID() } });
    expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
    return (await r.json()) as { id: string };
  };
  const cargo = await enviar("/api/v1/cargos", { nome: `Cuidadora Folha ${s}` });
  const pessoa = await enviar("/api/v1/pessoas", { nome, tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "expediente_5x2", turno: "D" });
  // Sem ninguém recebendo benefício não há o que calcular nem aprovar.
  const perfil = (await (await page.request.get(`/api/v1/pessoas/${pessoa.id}`)).json()) as { vinculos: Array<{ id: string }> };
  await enviar(`/api/v1/vinculos/${perfil.vinculos[0]!.id}/elegibilidade`, {
    tipo: "mudanca",
    a_partir_de: "2026-01-05",
    valor: { va: true, vt: false, adiantamento: false },
    motivo: "Teste sintético",
  });
  // Os testes dividem o servidor: se o valor já vigora, o 422 `vigencia_anterior` é esperado.
  const va = await page.request.put("/api/v1/parametros/va_dia", {
    data: { a_partir_de: "2026-01-01", valor: 2_000, motivo: "Valor sintético" },
    headers: { Origin: baseURL!, "Idempotency-Key": crypto.randomUUID() },
  });
  if (!va.ok()) expect(await va.text()).toContain("vigencia_anterior");
  const tipos = (await (await page.request.get("/api/v1/ocorrencia-tipos")).json()) as Array<{ id: string; nome: string }>;
  const falta = tipos.find((t) => t.nome === "Falta")!;
  await enviar("/api/v1/ocorrencias", { pessoa_id: pessoa.id, tipo_id: falta.id, inicio: "2026-08-04" });
  await enviar("/api/v1/ocorrencias", { pessoa_id: pessoa.id, tipo_id: falta.id, inicio: "2026-08-11" });

  const rubricas = (await (await page.request.get("/api/v1/folha-rubricas")).json()) as { colunas: Array<{ medida: string; rotulo: string; codigo: string | null }> };
  const faltas = rubricas.colunas.find((col) => col.medida === "dias_faltas")!;
  const coluna = faltas.codigo ?? faltas.rotulo;

  await page.goto("/beneficios?competencia=2026-08");
  await page.getByRole("button", { name: /^(Calcular|Recalcular)$/ }).click();
  await page.getByRole("button", { name: "Aprovar" }).click();
  await page.getByRole("dialog", { name: "Aprovar ago/2026?" }).getByRole("button", { name: "Aprovar" }).click();
  await expect(page.getByText("Aprovado.")).toBeVisible();

  await page.getByRole("main").getByRole("link", { name: "Folha do mês" }).click();
  await expect(page.getByText("Aprovado v1")).toBeVisible();
  const linha = page.getByRole("row").filter({ hasText: maiusculas });
  await linha.getByRole("button", { name: `Copiar as datas das faltas de ${maiusculas}` }).click();
  expect((await page.evaluate(() => navigator.clipboard.readText())).split(/\r?\n/)).toEqual(["04/08/2026", "11/08/2026"]);
  await linha.getByRole("button", { name: `Copiar ${coluna} de ${maiusculas}: 2` }).click();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe("2");
  await page.getByRole("button", { name: `Copiar a coluna ${coluna}` }).click();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toContain("2");

  const marca = page.getByRole("checkbox", { name: `Lançado na folha: ${maiusculas}` });
  // A caixa marca na hora; recarregar antes da resposta cancelaria a gravação.
  const gravado = page.waitForResponse((r) => r.request().method() === "PUT" && r.url().includes("/folha/"));
  await marca.check();
  expect((await gravado).ok()).toBe(true);
  await expect(marca).toBeChecked();
  await page.reload();
  await expect(marca).toBeChecked();

  // Enviada e depois retificada com mais uma falta: a aba Complemento traz só a diferença.
  await enviar("/api/v1/fechamentos/2026-08/enviado", { data: "2026-09-01" });
  await enviar("/api/v1/ocorrencias", { pessoa_id: pessoa.id, tipo_id: falta.id, inicio: "2026-08-18" });
  const deriva = (await (await page.request.get("/api/v1/fechamentos/2026-08/deriva")).json()) as { assinatura: string };
  await enviar("/api/v1/fechamentos/2026-08/retificar", { motivo: "Falta lançada depois do envio", assinatura: deriva.assinatura });
  await page.reload();
  await page.getByRole("radio", { name: "Complemento" }).click();
  const complemento = page.getByRole("table", { name: /^Complemento/ }).getByRole("row").filter({ hasText: maiusculas });
  await expect(complemento).toContainText("2 → 3");
  await expect(complemento).toContainText("+ 18/08/2026");
  await complemento.getByRole("button", { name: `Copiar ${coluna} de ${maiusculas}: 1` }).click();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe("1");
  const marcaDoComplemento = complemento.getByRole("checkbox", { name: `Lançado na folha: ${maiusculas}` });
  const salvo = page.waitForResponse((r) => r.request().method() === "PUT" && r.url().includes("/complemento/"));
  await marcaDoComplemento.check();
  expect((await salvo).ok()).toBe(true);
  await page.reload();
  await expect(marcaDoComplemento).toBeChecked();
});
