// Tela "Agora" contra o servidor real (F1, fatia 2): às 02:00, o plantão em curso é o noturno que começou às 19:00 da
// véspera (o noturno pertence ao dia de início). O relógio do navegador é simulado; o instante vai dele para a API.
// Equipe, pessoas e telefones são sintéticos (ADR 0016); o telefone é montado na execução.
import { type APIRequestContext, expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

const VESPERA = "2026-06-09";
const MADRUGADA = new Date("2026-06-10T02:00:00-03:00");
const telefone = (final: string) => ["(", "6", "7", ") ", "9", "8", "7", "6", "5", "-", final].join("");

async function criar(request: APIRequestContext, base: string, caminho: string, corpo: unknown, chave?: string) {
  const r = await request.post(`${base}${caminho}`, {
    data: corpo,
    headers: { Origin: base, ...(chave ? { "Idempotency-Key": chave } : {}) },
  });
  expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
  return (await r.json()) as { id: string; versao_lideres?: string };
}

test("abrir o Agora às 02:00 mostra o noturno da véspera, com a líder e o Ligar", async ({ page, baseURL }) => {
  const base = baseURL!;
  await entrarComoDirecao(page);

  await test.step("a Direção tem uma equipe noturna com líder e um membro", async () => {
    const sufixo = Date.now().toString(36).slice(-5);
    const equipe = await criar(page.request, base, "/api/v1/equipes", {
      codigo: `N${sufixo}`.toUpperCase().slice(0, 8),
      nome: "Noturna E2E",
      turno: "N",
      hora_inicio: "19:00",
      hora_fim: "07:00",
      ancora: VESPERA,
      vigente_desde: "2026-01-01",
    });
    const cargo = await criar(page.request, base, "/api/v1/cargos", { nome: `Cuidadora Noturna E2E ${sufixo}` });
    const pessoa = (nome: string, final: string) =>
      criar(
        page.request,
        base,
        "/api/v1/pessoas",
        { nome, telefone: telefone(final), tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "plantao_12x36", equipe_id: equipe.id },
        `e2e-agora-${sufixo}-${final}`,
      );
    const rita = await pessoa("Rita Plantonista Sintética", "4321");
    await pessoa("Caio Plantonista Sintético", "1234");
    await criar(page.request, base, `/api/v1/equipes/${equipe.id}/lider`, {
      pessoa_id: rita.id,
      a_partir_de: "2026-01-05",
      tipo: "mudanca",
      versao: equipe.versao_lideres,
    });
  });

  await test.step("às 02:00 do dia seguinte, o Agora mostra o plantão que começou às 19:00", async () => {
    await page.clock.setFixedTime(MADRUGADA);
    await page.goto("/agora");
    await expect(page.getByRole("heading", { level: 1, name: "Agora" })).toBeVisible();
    await expect(page.getByText("Quarta-feira, 10 de junho · 02:00")).toBeVisible();
    const emCurso = page.getByRole("region", { name: "Em plantão agora" });
    const plantao = emCurso.getByRole("region", { name: /Noturna E2E/ });
    await expect(plantao.getByText("Começou ontem às 19:00 · termina hoje às 07:00")).toBeVisible();
    await expect(plantao.getByText("Líder")).toBeVisible();
    await expect(plantao.getByRole("link", { name: "Rita Plantonista Sintética", exact: true })).toBeVisible();
    await expect(plantao.getByRole("link", { name: "Ligar para Rita Plantonista Sintética" })).toHaveAttribute("href", /^tel:\d{11}$/);
    await expect(plantao.getByRole("link", { name: "Caio Plantonista Sintético", exact: true })).toBeVisible();
  });
});
