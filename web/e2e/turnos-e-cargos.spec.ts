// Cargo completo e turno da equipe contra o servidor real (F1, fatia 4a). Cargos e equipes fictícios, criados na hora
// (ADR 0016). O nome do arquivo o põe depois de contas.spec, que precisa do banco sem instalação.
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

const sufixo = () => `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;

test("cargo completo: cria com jornada e salário, reordena e a ordem fica depois de recarregar", async ({ page, baseURL }) => {
  const base = baseURL!;
  const s = sufixo();
  const nome = `Recepção Fictícia ${s}`;
  await page.setViewportSize({ width: 1600, height: 1000 });
  await entrarComoDirecao(page);
  // Um cargo no topo da ordem da casa, para haver com quem trocar de lugar (sem ordem, ele iria para o fim).
  const r = await page.request.post(`${base}/api/v1/cargos`, {
    data: { nome: `Portaria Fictícia ${s}`, padroes: { ordem: 5 } },
    headers: { Origin: base },
  });
  expect(r.ok(), await r.text()).toBe(true);
  await page.goto("/?config=cargos");

  await test.step("cria o cargo com identificação, jornada e salário", async () => {
    await page.getByRole("button", { name: "Novo cargo" }).click();
    const dlg = page.getByRole("dialog", { name: "Novo cargo" });
    await dlg.getByRole("textbox", { name: "Nome" }).fill(nome);
    await dlg.getByRole("textbox", { name: "Código (opcional)" }).fill(s.slice(0, 6).toUpperCase());
    await dlg.getByRole("radio", { name: "Informal" }).click();
    await dlg.getByRole("button", { name: "Segunda a Sábado" }).click();
    await dlg.getByRole("textbox", { name: "Início" }).fill("0800");
    await dlg.getByRole("textbox", { name: "Fim" }).fill("12:00");
    await dlg.getByRole("textbox", { name: "Carga horária (horas)" }).fill("24");
    await dlg.getByRole("textbox", { name: "Salário (opcional)" }).fill("1.900,00");
    await dlg.getByRole("button", { name: "Criar cargo" }).click();
    await expect(page.getByText("Cargo criado.")).toBeVisible();
  });

  const tabela = page.getByRole("table", { name: "Cargos" });
  const linha = tabela.getByRole("row").filter({ hasText: nome });
  await test.step("a linha mostra regime, vínculo, jornada, carga e salário", async () => {
    await expect(linha).toContainText("Expediente fixo");
    await expect(linha).toContainText("Informal");
    await expect(linha).toContainText("Segunda a Sábado");
    await expect(linha).toContainText("08:00–12:00");
    await expect(linha).toContainText("24 h/semana");
    await expect(linha).toContainText("R$ 1.900,00");
  });

  await test.step("sobe uma posição pelo teclado e continua lá depois de recarregar", async () => {
    const nomes = () => tabela.getByRole("button", { name: /^Editar / }).evaluateAll((bs) => bs.map((b) => b.getAttribute("aria-label")));
    const antes = await nomes();
    const i = antes.indexOf(`Editar ${nome}`);
    expect(i).toBeGreaterThan(0); // entrou no fim
    await page.getByRole("button", { name: `Reordenar ${nome}` }).press("ArrowUp");
    await expect.poll(nomes).toEqual([...antes.slice(0, i - 1), antes[i], antes[i - 1], ...antes.slice(i + 1)]);
    await page.reload();
    await expect.poll(nomes).toEqual([...antes.slice(0, i - 1), antes[i], antes[i - 1], ...antes.slice(i + 1)]);
  });
});

test("equipe com turno errado: avisa na hora e corrige turno e horário juntos", async ({ page, baseURL }) => {
  const base = baseURL!;
  const codigo = `T${sufixo()}`.toUpperCase().slice(0, 8);
  await page.setViewportSize({ width: 1600, height: 1000 });
  await entrarComoDirecao(page);
  // Equipe diurna 07:00–19:00 que, na prática, é o plantão da noite.
  const r = await page.request.post(`${base}/api/v1/equipes`, {
    data: { codigo, nome: null, turno: "D", hora_inicio: "07:00", hora_fim: "19:00", ancora: "2026-06-09", vigente_desde: "2026-01-01" },
    headers: { Origin: base },
  });
  expect(r.ok(), await r.text()).toBe(true);

  await page.goto("/?config=equipes");
  await page.getByRole("button", { name: `Editar ${codigo}` }).click();
  const dlg = page.getByRole("dialog", { name: codigo });
  await dlg.getByRole("textbox", { name: "Entrada" }).fill("19:00");
  await dlg.getByRole("textbox", { name: "Saída" }).fill("07:00");
  await expect(dlg.getByText("19:00–07:00 atravessa a meia-noite: o turno é noturno, não diurno.")).toBeVisible();
  await dlg.getByRole("button", { name: "Usar noturno" }).click();
  await dlg.getByRole("button", { name: "Salvar" }).click();
  await expect(page.getByText("Plantão salvo.")).toBeVisible();

  const equipes = (await (await page.request.get(`${base}/api/v1/equipes`, { headers: { Origin: base } })).json()) as Array<{
    codigo: string;
    turno: string;
    hora_inicio: string;
    hora_fim: string;
  }>;
  expect(equipes.find((e) => e.codigo === codigo)).toMatchObject({ turno: "N", hora_inicio: "19:00", hora_fim: "07:00" });
});
