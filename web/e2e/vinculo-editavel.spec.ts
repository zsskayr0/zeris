// D53 contra o servidor real: o caso das admissões trocadas (auditoria §7.4), corrigido só pela tela, sem sobras.
// Dados sintéticos (ADR 0016).
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

test("admissões trocadas se corrigem pela tela, terminando com uma linha de cargo por vínculo", async ({ page, baseURL }) => {
  const s = `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
  const erros: string[] = [];
  page.on("pageerror", (e) => erros.push(e.message));
  await page.setViewportSize({ width: 1500, height: 1100 });
  await entrarComoDirecao(page);
  const enviar = async (caminho: string, data: unknown) => {
    const r = await page.request.post(caminho, { data, headers: { Origin: baseURL!, "Idempotency-Key": crypto.randomUUID() } });
    expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
    return (await r.json()) as { id: string; vinculo_id: string };
  };
  const nomes = { c1: `Cuidadora ${s}`, c2: `Recepcionista ${s}`, c3: `Cozinheira ${s}`, c4: `Faxineira ${s}` };
  const c = {
    c1: await enviar("/api/v1/cargos", { nome: nomes.c1 }),
    c2: await enviar("/api/v1/cargos", { nome: nomes.c2 }),
    c3: await enviar("/api/v1/cargos", { nome: nomes.c3 }),
    c4: await enviar("/api/v1/cargos", { nome: nomes.c4 }),
  };

  // O CLT com a admissão errada (2024), desligado sem data; o informal com a admissão errada (2019) e três linhas de cargo.
  const pessoa = await enviar("/api/v1/pessoas", { nome: `Trocada ${s} Sintética`, tipo: "clt", inicio: "2024-01-15", cargo_id: c.c1.id, tipo_escala: "expediente_5x2", turno: "D" });
  await enviar(`/api/v1/vinculos/${pessoa.vinculo_id}/desligar`, { desconhecida: true });
  const informal = await enviar(`/api/v1/pessoas/${pessoa.id}/readmitir`, { tipo: "informal", inicio: "2019-03-07", cargo_id: c.c2.id });
  for (const [cargo, data] of [[c.c3.id, "2021-06-01"], [c.c4.id, "2022-09-01"]]) {
    await enviar(`/api/v1/vinculos/${informal.vinculo_id}/cargo`, { valor: cargo, a_partir_de: data, tipo: "mudanca" });
  }

  await page.goto(`/pessoas/${pessoa.id}?aba=vinculo`);
  await expect(page.getByRole("region", { name: "Linha do tempo dos vínculos" })).toBeVisible();

  const data = async (dlg: ReturnType<typeof page.getByRole>, rotulo: string, valor: string) => {
    const campo = dlg.getByRole("textbox", { name: rotulo });
    await campo.fill(valor);
    await campo.press("Tab");
  };
  // O número do vínculo segue a ordem das admissões, que muda no meio do caso: acha-se o cartão pelo tipo.
  const cartao = (tipo: string) => page.getByRole("heading").filter({ hasText: new RegExp(`vínculo.*${tipo}`) }).locator("xpath=..");
  const editar = async (tipo: string) => {
    await cartao(tipo).getByRole("button", { name: /^Editar o / }).click();
    return page.getByRole("dialog", { name: /^Editar o / });
  };
  const editarLinhas = async (tipo: string) => {
    const cabecalho = cartao(tipo).getByRole("button", { expanded: false }).first();
    if (await cabecalho.isVisible()) await cabecalho.click();
    await cartao(tipo).getByRole("button", { name: "Editar linhas de cargos" }).click();
    return page.getByRole("form", { name: "Editar linhas de cargos" });
  };

  await test.step("1. o informal passa a 'saída sem data': não cobre dia algum", async () => {
    const dlg = await editar("Informal");
    await dlg.getByRole("radio", { name: "Saída sem data" }).click();
    await dlg.getByRole("button", { name: "Salvar" }).click();
    await expect(page.getByText("Vínculo salvo.").last()).toBeVisible();
    await expect(dlg).toHaveCount(0);
  });

  await test.step("2. o CLT vai para 2019, de março a agosto", async () => {
    const dlg = await editar("CLT");
    await data(dlg, "Admissão", "07/03/2019");
    await dlg.getByRole("radio", { name: "Encerrado em" }).click();
    await data(dlg, "Último dia do vínculo", "17/08/2019");
    await dlg.getByRole("button", { name: "Salvar" }).click();
    await expect(page.getByText("Vínculo salvo.").last()).toBeVisible();
    await expect(dlg).toHaveCount(0);
  });

  await test.step("3. o cargo certo do CLT, pela tabela", async () => {
    const form = await editarLinhas("CLT");
    await form.getByRole("button", { name: /^Cargo:/ }).click();
    await page.getByRole("option", { name: nomes.c3 }).click();
    await form.getByRole("button", { name: "Salvar linhas" }).click();
    // O formulário some quando o PUT termina (o aviso de uma etapa anterior ainda pode estar na tela).
    await expect(form).toHaveCount(0);
  });

  await test.step("4. o informal volta a ser aberto, de 2024; a tela mostra o que será apagado", async () => {
    const dlg = await editar("Informal");
    await data(dlg, "Admissão", "14/01/2024");
    await dlg.getByRole("radio", { name: "Em aberto" }).click();
    await dlg.getByRole("button", { name: "Salvar" }).click();
    await expect(dlg.getByRole("list", { name: "Linhas que serão apagadas" })).toBeVisible();
    await dlg.getByRole("button", { name: "Confirmar" }).click();
    await expect(page.getByText("Vínculo salvo.").last()).toBeVisible();
    await expect(dlg).toHaveCount(0);
  });

  await test.step("5. o cargo certo do informal, pela tabela", async () => {
    const form = await editarLinhas("Informal");
    await form.getByRole("button", { name: /^Cargo:/ }).click();
    await page.getByRole("option", { name: nomes.c1 }).click();
    await form.getByRole("button", { name: "Salvar linhas" }).click();
    // O formulário some quando o PUT termina (o aviso de uma etapa anterior ainda pode estar na tela).
    await expect(form).toHaveCount(0);
  });

  await test.step("sem sobras: uma linha de cargo por vínculo, com os cargos certos", async () => {
    const r = await page.request.get(`/api/v1/pessoas/${pessoa.id}`);
    const perfil = (await r.json()) as { vinculos: Array<{ id: string; tipo: string; inicio: string; encerramento: string | null; cargo: Array<{ valor: { id: string }; inicio: string; fim: string | null }> }> };
    expect(perfil.vinculos).toHaveLength(2);
    const clt = perfil.vinculos.find((v) => v.tipo === "clt")!;
    const inf = perfil.vinculos.find((v) => v.tipo === "informal")!;
    expect([clt.inicio, clt.encerramento]).toEqual(["2019-03-07", "2019-08-17"]);
    expect(clt.cargo).toHaveLength(1);
    expect(clt.cargo[0]!.valor.id).toBe(c.c3.id);
    expect(inf.inicio).toBe("2024-01-14");
    expect(inf.cargo).toHaveLength(1);
    expect(inf.cargo[0]).toMatchObject({ inicio: "2024-01-14", fim: null });
    expect(inf.cargo[0]!.valor.id).toBe(c.c1.id);
  });
  expect(erros).toEqual([]);
});
