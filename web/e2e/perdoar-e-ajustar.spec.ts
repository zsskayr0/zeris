// Concessões contra o servidor real (F3, fatia 5; D46): perdoar uma falta, dar um dia e fixar o valor em Benefícios,
// fixar uma célula da Folha e revogar. Pessoa sintética (ADR 0016).
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

test("perdoar → ± dias e valor final → célula da folha → revogar", async ({ page, baseURL }) => {
  test.setTimeout(60_000);
  const s = `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
  const nome = `Concessao ${s} Sintética`;
  const maiusculas = nome.toLocaleUpperCase("pt-BR");
  await page.setViewportSize({ width: 1500, height: 1000 });
  await entrarComoDirecao(page);
  const enviar = async (caminho: string, data: unknown) => {
    const r = await page.request.post(caminho, { data, headers: { Origin: baseURL!, "Idempotency-Key": crypto.randomUUID() } });
    expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
    return (await r.json()) as { id: string };
  };
  const cargo = await enviar("/api/v1/cargos", { nome: `Cuidadora Concessão ${s}` });
  const pessoa = await enviar("/api/v1/pessoas", { nome, tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "expediente_5x2", turno: "D" });
  const perfil = (await (await page.request.get(`/api/v1/pessoas/${pessoa.id}`)).json()) as { vinculos: Array<{ id: string }> };
  await enviar(`/api/v1/vinculos/${perfil.vinculos[0]!.id}/elegibilidade`, {
    tipo: "mudanca",
    a_partir_de: "2026-01-05",
    valor: { va: true, vt: false, adiantamento: false },
    motivo: "Teste sintético",
  });
  const va = await page.request.put("/api/v1/parametros/va_dia", {
    data: { a_partir_de: "2026-01-01", valor: 2_000, motivo: "Valor sintético" },
    headers: { Origin: baseURL!, "Idempotency-Key": crypto.randomUUID() },
  });
  if (!va.ok()) expect(await va.text()).toContain("vigencia_anterior");
  const tipos = (await (await page.request.get("/api/v1/ocorrencia-tipos")).json()) as Array<{ id: string; nome: string }>;
  const falta = tipos.find((t) => t.nome === "Falta")!;
  await enviar("/api/v1/ocorrencias", { pessoa_id: pessoa.id, tipo_id: falta.id, inicio: "2026-01-13" });

  // Perdoar, na própria ocorrência.
  await page.goto("/ocorrencias?competencia=2026-01");
  await page.getByRole("button", { name: `Perdoar Falta de ${nome} em 13/01` }).click();
  const perdoar = page.getByRole("dialog", { name: `Perdoar Falta de ${nome} em 13/01` });
  await perdoar.getByRole("radio", { name: "Ambos" }).click();
  await perdoar.getByLabel("Motivo").fill("Combinado sintético");
  await perdoar.getByRole("button", { name: "Perdoar" }).click();
  await expect(page.getByRole("button", { name: "perdoado · Ambos" })).toBeVisible();

  // Benefícios de fevereiro (a falta é de janeiro): um dia a mais e depois um valor final.
  await page.goto("/beneficios?competencia=2026-02");
  await page.getByRole("button", { name: /^(Calcular|Recalcular)$/ }).click();
  const confirmar = page.getByRole("dialog", { name: "Recalcular fev/2026?" });
  if (await confirmar.isVisible()) await confirmar.getByRole("button", { name: "Recalcular" }).click();
  const celula = page.getByRole("button", { name: `VA de ${nome}` });
  const comoChegou = page.getByRole("dialog", { name: `Como chegou: VA de ${nome}` });
  const abrirAjuste = async () => {
    await celula.click();
    await comoChegou.getByRole("button", { name: /^(Ajustar|Mudar ajuste)$/ }).click();
    return page.getByRole("dialog", { name: "Ajustar VA" });
  };
  let dlg = await abrirAjuste();
  await dlg.getByRole("radio", { name: "Dias" }).click();
  await dlg.getByLabel("Dias de VA").fill("+1");
  await dlg.getByLabel("Motivo").fill("Dia combinado");
  await dlg.getByRole("button", { name: "Salvar" }).click();
  await expect(celula).toContainText("Ajustado");

  dlg = await abrirAjuste();
  await dlg.getByLabel("Valor final").fill("500,00");
  await dlg.getByLabel("Motivo").fill("Valor combinado");
  await dlg.getByRole("button", { name: "Salvar" }).click();
  await expect(celula).toContainText("500,00");
  await celula.click();
  const bloco = comoChegou.getByRole("region", { name: "Ajustado" });
  await expect(bloco).toContainText("Valor combinado");
  await expect(bloco).toContainText("Dia combinado");
  await page.keyboard.press("Escape");

  // Folha de janeiro: a falta perdoada já aparece marcada; uma célula vazia recebe um valor fixo, que depois se revoga.
  const rubricas = (await (await page.request.get("/api/v1/folha-rubricas")).json()) as { colunas: Array<{ medida: string; rotulo: string; codigo: string | null }> };
  const noturno = rubricas.colunas.find((c) => c.medida === "adicional_noturno")!;
  const coluna = noturno.codigo ?? noturno.rotulo;
  await page.goto("/folha?competencia=2026-01");
  const linha = page.getByRole("row").filter({ hasText: maiusculas });
  await expect(linha.getByText("Ajustado")).toHaveCount(1);
  await linha.getByRole("button", { name: `Ajustar ${coluna} de ${maiusculas}` }).click();
  const fixar = page.getByRole("dialog", { name: new RegExp(`de ${maiusculas}$`) });
  await fixar.getByLabel("Valor final").fill("2:00");
  await fixar.getByLabel("Motivo").fill("Acerto sintético");
  await fixar.getByRole("button", { name: "Salvar" }).click();
  await expect(linha.getByText("Ajustado")).toHaveCount(2);
  await expect(linha).toContainText("002:00");
  await linha.getByRole("button", { name: new RegExp(`^Como chegou: ${coluna} `) }).click();
  await page.getByRole("region", { name: "Ajustado" }).getByRole("button", { name: /^Revogar:/ }).click();
  const revogar = page.getByRole("dialog", { name: "Revogar" });
  await revogar.getByLabel("Motivo").fill("Fim do teste");
  await revogar.getByRole("button", { name: "Revogar" }).click();
  await expect(linha.getByText("Ajustado")).toHaveCount(1);
});
