// Escala completa contra o servidor real (F2, fatia 2): quem trabalha = escala + exceções. O atestado tira a pessoa do
// Agora e do calendário; o extra que cobre aparece nos dois. A troca no noturno vale para o dia de início do plantão.
// Equipes, pessoas e telefones são sintéticos (ADR 0016); o telefone é montado na execução.
import { type APIRequestContext, expect, type Page, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

const sufixo = () => `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
const telefone = (final: string) => ["(", "6", "7", ") ", "9", "8", "7", "6", "5", "-", final].join("");

async function postar<T>(request: APIRequestContext, base: string, caminho: string, corpo: unknown, chave?: string): Promise<T> {
  const r = await request.post(`${base}${caminho}`, { data: corpo, headers: { Origin: base, ...(chave ? { "Idempotency-Key": chave } : {}) } });
  expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
  return (await r.json()) as T;
}

/** Uma equipe (D 07–19 ou N 19–07) com âncora no dia dado e as pessoas, todas 12x36 desde janeiro. */
async function equipeCom(page: Page, base: string, s: string, turno: "D" | "N", ancora: string, nomes: string[]) {
  const equipe = await postar<{ id: string; codigo: string }>(page.request, base, "/api/v1/equipes", {
    codigo: `${turno}${s.slice(-6)}`.toUpperCase(),
    nome: `${turno === "D" ? "Diurna" : "Noturna"} Escala ${s}`,
    turno,
    hora_inicio: turno === "D" ? "07:00" : "19:00",
    hora_fim: turno === "D" ? "19:00" : "07:00",
    ancora,
    vigente_desde: "2026-01-01",
  });
  const cargo = await postar<{ id: string }>(page.request, base, "/api/v1/cargos", { nome: `Cuidadora ${turno} ${s}` });
  const ids: string[] = [];
  for (const [i, nome] of nomes.entries()) {
    const p = await postar<{ id: string }>(
      page.request,
      base,
      "/api/v1/pessoas",
      { nome, telefone: telefone(`${turno === "D" ? 1 : 5}${i}${i}${i}`), tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "plantao_12x36", equipe_id: equipe.id },
      `e2e-escala-${s}-${turno}-${i}`,
    );
    ids.push(p.id);
  }
  return { ...equipe, ids };
}

async function tipoDe(page: Page, base: string, efeito: string) {
  const r = await page.request.get(`${base}/api/v1/ocorrencia-tipos`);
  const tipos = (await r.json()) as Array<{ id: string; efeito: string; ativo: boolean }>;
  return tipos.find((t) => t.ativo && t.efeito === efeito)!.id;
}

test("lançar atestado → some do Agora e do calendário; extra que cobre → aparece", async ({ page, baseURL }) => {
  const base = baseURL!;
  const s = sufixo();
  const ana = `Ana Diurna ${s} Sintética`;
  const beto = `Beto Diurno ${s} Sintético`;
  const caio = `Caio Noturno ${s} Sintético`;
  await page.setViewportSize({ width: 1600, height: 1000 });
  await entrarComoDirecao(page);
  const diurna = await equipeCom(page, base, s, "D", "2026-06-16", [ana, beto]);
  await equipeCom(page, base, s, "N", "2026-06-15", [caio]);
  await page.clock.setFixedTime(new Date("2026-06-16T10:00:00-03:00"));

  await test.step("no calendário, o plantão de 16/06 abre o detalhe e o \"Lançar falta\" registra o atestado de Ana", async () => {
    await page.goto("/escala?visao=mes&dia=2026-06-01");
    await page.getByRole("button", { name: new RegExp(`^${diurna.codigo}, 16/06: 2 pessoas$`) }).click();
    const dlg = page.getByRole("dialog");
    await dlg.getByRole("button", { name: "Lançar falta" }).click();
    await expect(dlg.getByRole("textbox", { name: "Data" })).toHaveValue("16/06/2026");
    await dlg.getByRole("combobox", { name: "Pessoa" }).fill(ana.split(" ").slice(0, 3).join(" "));
    await page.getByRole("option", { name: new RegExp(ana) }).click();
    await dlg.getByRole("button", { name: /^Tipo/ }).click();
    await page.getByRole("option", { name: "Atestado", exact: true }).click();
    await dlg.getByRole("textbox", { name: "Até (opcional)" }).fill("18/06/2026");
    // A prévia aparece quando o "Até" perde o foco e empurra o botão: espera por ela antes de clicar.
    await dlg.getByRole("textbox", { name: "Até (opcional)" }).press("Tab");
    await expect(dlg.getByText("2 plantões: 16, 18/06", { exact: false })).toBeVisible();
    await dlg.getByRole("button", { name: "Lançar", exact: true }).click();
    await expect(page.getByText("Ocorrência lançada.")).toBeVisible();
  });

  await test.step("Ana sai do calendário (16 e 18/06) e do Agora", async () => {
    await page.goto("/escala?visao=mes&dia=2026-06-01");
    await expect(page.getByRole("button", { name: new RegExp(`^${diurna.codigo}, 16/06: 1 pessoa, 1 ausência$`) })).toBeVisible();
    const linha = page.getByRole("row", { name: new RegExp(`^${ana}`) });
    await expect(linha.getByText("Atestado até 18/06")).toHaveCount(1); // em 18/06, o último dia, só "Atestado"
    await page.goto("/agora");
    const plantao = page.getByRole("region", { name: "Em plantão agora" }).getByRole("region", { name: new RegExp(diurna.codigo) });
    await expect(plantao.getByRole("list", { name: `Plantão ${diurna.codigo}` }).getByText(ana)).toHaveCount(0);
    await expect(plantao.getByRole("list", { name: "Fora deste plantão" })).toContainText(`${ana}Atestado até 18/06`);
  });

  await test.step("o extra de Caio cobrindo o atestado aparece no Agora e no calendário", async () => {
    const [atestado] = (await (await page.request.get(`${base}/api/v1/ocorrencias?competencia=2026-06`)).json()).itens.filter(
      (l: { pessoa_nome: string }) => l.pessoa_nome === ana,
    );
    await postar(
      page.request,
      base,
      "/api/v1/ocorrencias",
      {
        tipo_id: await tipoDe(page, base, "extra"),
        inicio: "2026-06-16",
        pessoa_id: (await (await page.request.get(`${base}/api/v1/ocorrencias/sugestoes?texto=${encodeURIComponent(caio)}&data=2026-06-16`)).json())[0].pessoa_id,
        cobre_ocorrencia_id: atestado.id,
        extra: { modalidade: "interno_por_fora", valor_centavos: 15000 },
      },
      `e2e-escala-extra-${s}`,
    );
    await page.goto("/agora");
    const plantao = page.getByRole("region", { name: "Em plantão agora" }).getByRole("region", { name: new RegExp(diurna.codigo) });
    await expect(plantao.getByRole("list", { name: `Plantão ${diurna.codigo}` }).getByRole("listitem").filter({ hasText: caio })).toContainText(`extra · cobrindo ${ana}`);
    await page.goto("/escala?visao=mes&dia=2026-06-01");
    await expect(page.getByRole("button", { name: new RegExp(`^${diurna.codigo}, 16/06: 2 pessoas, 1 ausência, 1 extra$`) })).toBeVisible();
  });
});

test("troca no noturno: o plantão de 19:00 de 16/06 é o dia 16, mesmo de madrugada", async ({ page, baseURL }) => {
  const base = baseURL!;
  const s = sufixo();
  const davi = `Davi Noturno ${s} Sintético`;
  const elisa = `Elisa Noturna ${s} Sintética`;
  await page.setViewportSize({ width: 1600, height: 1000 });
  await entrarComoDirecao(page);
  const noturna = await equipeCom(page, base, s, "N", "2026-06-16", [davi]);
  await equipeCom(page, base, `${s}b`, "N", "2026-06-17", [elisa]);
  await page.clock.setFixedTime(new Date("2026-06-17T02:00:00-03:00"));

  await test.step("Davi cede o noturno de 16/06 para Elisa: prévia, aviso e registro", async () => {
    await page.goto("/escala?visao=mes&dia=2026-06-01");
    await page.getByRole("button", { name: "Registrar troca" }).click();
    const form = page.getByRole("form", { name: "Registrar troca" });
    await form.getByRole("button", { name: /^Quem cede o plantão/ }).click();
    await page.getByRole("option", { name: davi }).click();
    await form.getByRole("textbox", { name: "Plantão do dia" }).fill("16/06/2026");
    await form.getByRole("button", { name: /^Quem assume/ }).click();
    await page.getByRole("option", { name: elisa }).click();
    const previa = form.getByRole("region", { name: "Prévia da troca" });
    await expect(previa).toContainText(`${noturna.codigo} 19:00–07:00: sai ${davi}, entra ${elisa}`);
    await form.getByRole("button", { name: "Registrar troca" }).click();
    await expect(page.getByText("Troca registrada.")).toBeVisible();
  });

  await test.step("às 02:00 de 17/06, o Agora mostra Elisa no lugar de Davi no noturno de 16", async () => {
    await page.goto("/agora");
    const plantao = page.getByRole("region", { name: "Em plantão agora" }).getByRole("region", { name: new RegExp(noturna.codigo) });
    await expect(plantao.getByRole("list", { name: `Plantão ${noturna.codigo}` }).getByRole("listitem").filter({ hasText: elisa })).toContainText(
      `troca · no lugar de ${davi}`,
    );
    await expect(plantao.getByRole("list", { name: "Fora deste plantão" })).toContainText(`${davi}Troca com ${elisa}`);
  });

  await test.step("no calendário, o 16/06 do noturno marca a troca", async () => {
    await page.goto("/escala?visao=mes&dia=2026-06-01");
    await expect(page.getByRole("button", { name: new RegExp(`^${noturna.codigo}, 16/06: 1 pessoa, 1 troca$`) })).toBeVisible();
    await expect(page.getByRole("row", { name: new RegExp(`^${davi}`) }).getByText(`Troca com ${elisa}`)).toBeVisible();
  });
});
