// Pessoas — seleção múltipla e alteração em lote (F1, fatia 4b): prévia, gravar, desfazer. Só dados fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { criarBanco, linha, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-07";

function abrir(papel: "direcao" | "administrativo" | "consulta" = "administrativo") {
  const banco = criarBanco(HOJE);
  const rotas = rotasPessoas(banco, { papel });
  // Guarda corpo e cabeçalhos dos pedidos de lote.
  const chamadas: Array<{ rota: string; corpo: unknown; chave: string | null }> = [];
  for (const rota of ["POST /api/v1/lotes/previa", "POST /api/v1/lotes", "POST /api/v1/lotes/:id/desfazer"]) {
    const m = rotas[rota]!;
    rotas[rota] = async (req, params) => {
      chamadas.push({ rota, corpo: await req.clone().json().catch(() => null), chave: req.headers.get("Idempotency-Key") });
      return m(req, params);
    };
  }
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario(papel), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...rotas,
  });
  const app = criarApp(createMemoryHistory({ initialEntries: ["/pessoas"] }));
  render(<App app={app} />);
  return { banco, chamadas };
}

const tabela = async () => {
  const t = await screen.findByRole("table", { name: "Pessoas" });
  await waitFor(() => expect(within(t).queryAllByRole("row").length).toBeGreaterThan(1));
  await waitFor(() => expect(t).not.toHaveAttribute("aria-busy"));
  return t;
};

const caixas = (t: HTMLElement) => within(t).getAllByRole("checkbox", { name: /^Selecionar (?!todas)/ });

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => vi.useRealTimers());

describe("seleção múltipla", () => {
  it("marca uma, um intervalo com Shift e todas as filtradas; a barra conta e Esc limpa", async () => {
    const user = userEvent.setup();
    abrir();
    const t = await tabela();
    expect(screen.queryByRole("toolbar")).not.toBeInTheDocument();

    const cx = caixas(t);
    await user.click(cx[0]!);
    const barra = screen.getByRole("toolbar", { name: "Ações para as pessoas selecionadas" });
    expect(within(barra).getByText("1 selecionada")).toBeInTheDocument();

    fireEvent.click(cx[3]!, { shiftKey: true });
    expect(within(barra).getByText("4 selecionadas")).toBeInTheDocument();
    expect(cx.slice(0, 4).every((c) => c.getAttribute("aria-checked") === "true")).toBe(true);
    const cabecalho = within(t).getByRole("checkbox", { name: /^Selecionar todas as \d+ pessoas filtradas$/ });
    expect(cabecalho).toHaveAttribute("aria-checked", "mixed");

    await user.click(within(barra).getByRole("button", { name: `Selecionar todas as ${cx.length}` }));
    expect(within(barra).getByText(`${cx.length} selecionadas`)).toBeInTheDocument();
    expect(cabecalho).toHaveAttribute("aria-checked", "true");

    within(barra).getByRole("button", { name: "Limpar seleção" }).focus();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("toolbar")).not.toBeInTheDocument();
    expect(cabecalho).toHaveAttribute("aria-checked", "false");
  });

  it("quem sai do filtro sai da seleção", async () => {
    const user = userEvent.setup();
    abrir();
    const t = await tabela();
    const cx = caixas(t);
    await user.click(cx[0]!);
    await user.click(cx[1]!);
    const primeiro = cx[0]!.getAttribute("aria-label")!.replace("Selecionar ", "");
    await user.type(screen.getByRole("textbox", { name: "Buscar pessoa" }), primeiro);
    await waitFor(() => expect(within(screen.getByRole("toolbar")).getByText("1 selecionada")).toBeInTheDocument());
  });

  it("Consulta não edita: sem caixas nem barra", async () => {
    abrir("consulta");
    const t = await tabela();
    expect(within(t).queryAllByRole("checkbox")).toHaveLength(0);
  });
});

describe("alterar campo em lote", () => {
  it("equipe de 3 pessoas a partir de uma data: prévia (sem gravar) → gravar → resultado → Desfazer", async () => {
    const user = userEvent.setup();
    const { banco, chamadas } = abrir();
    const t = await tabela();
    const cx = caixas(t);
    // As três primeiras da lista; a terceira já fica na equipe de destino ("já está assim").
    const nomes = cx.slice(0, 3).map((c) => c.getAttribute("aria-label")!.replace("Selecionar ", ""));
    const pessoas = nomes.map((n) => banco.pessoas.find((p) => p.nome === n)!);
    const destino = linha(pessoas[2]!, "2027-01-01").equipe ?? banco.equipes[0]!;
    for (const c of cx.slice(0, 3)) await user.click(c);
    await user.click(screen.getByRole("button", { name: "Alterar campo…" }));

    const dlg = await screen.findByRole("dialog", { name: "Alterar campo" });
    expect(within(dlg).getByText("3 pessoas selecionadas")).toBeInTheDocument();
    for (const n of nomes) expect(within(dlg).getByText(n)).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: /^Campo/ }));
    await user.click(await screen.findByRole("option", { name: /^Plantão/ }));
    expect(within(dlg).getByRole("textbox", { name: "A partir de" })).toHaveValue("01/01/2027"); // equipe: 1º do mês seguinte
    expect(within(dlg).getByText("Fica agendada: até lá, vale o atual.")).toBeInTheDocument();

    await user.click(within(dlg).getByRole("button", { name: "Ver prévia" }));
    expect(within(dlg).getByText("Escolha o novo plantão.")).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: /^Novo plantão/ }));
    await user.click(await screen.findByRole("option", { name: new RegExp(`^${destino.codigo}`) }));
    await user.click(within(dlg).getByRole("button", { name: "Ver prévia" }));

    const prev = await screen.findByRole("dialog", { name: "Prévia das alterações" });
    const vinculos = pessoas.map((p) => linha(p, HOJE).vinculo!.id);
    expect(chamadas.find((c) => c.rota.endsWith("/lotes/previa"))?.corpo).toEqual({
      alteracao: {
        campo: "escala",
        valor: { tipo: "plantao_12x36", equipe_id: destino.id, turno: null },
        vigencia: { a_partir_de: "2027-01-01", tipo: "mudanca", motivo: null },
      },
      alvos: vinculos,
    });
    expect(chamadas.map((c) => c.rota)).toEqual(["POST /api/v1/lotes/previa"]); // a prévia não grava
    expect(within(prev).getByText("Nada foi gravado ainda.", { exact: false })).toBeInTheDocument();
    const linhas = within(within(prev).getByRole("table", { name: "Prévia" })).getAllByRole("row").slice(1);
    expect(linhas).toHaveLength(3);
    const ultima = linhas.find((r) => within(r).queryByText(nomes[2]!))!;
    expect(within(ultima).getByText("Já está assim")).toBeInTheDocument();
    const mudam = linhas.filter((r) => within(r).queryByText("Muda"));
    expect(mudam).toHaveLength(2);
    expect(within(prev).getByText("2 mudam")).toBeInTheDocument();
    expect(within(prev).getByText("1 já está assim")).toBeInTheDocument();

    await user.click(within(prev).getByRole("button", { name: "Gravar 2 alterações" }));
    const res = await screen.findByRole("dialog", { name: "Alterações gravadas" });
    const aplicar = chamadas.find((c) => c.rota === "POST /api/v1/lotes")!;
    expect(aplicar.chave).toBeTruthy();
    // Só os itens que mudam, cada um com a versão lida na prévia.
    expect((aplicar.corpo as { itens: Array<{ id: string; versao: number }> }).itens.map((i) => i.id)).toEqual(vinculos.slice(0, 2));
    expect((aplicar.corpo as { itens: Array<{ versao: number }> }).itens.every((i) => typeof i.versao === "number")).toBe(true);
    expect(within(res).getByText("2 alterações gravadas")).toBeInTheDocument();
    expect(linha(pessoas[0]!, "2027-01-01").equipe?.id).toBe(destino.id);
    expect(linha(pessoas[0]!, HOJE).equipe?.id).not.toBe(destino.id); // agendada: até lá, vale o atual

    await user.click(within(res).getByRole("button", { name: "Concluir" }));
    const aviso = await screen.findByText("2 alterações gravadas.");
    expect(screen.queryByRole("toolbar")).not.toBeInTheDocument(); // concluir limpa a seleção
    await user.click(within(aviso.closest("[role=status], li, div")!.parentElement!).getByRole("button", { name: "Desfazer" }));
    await screen.findByText("Lote desfeito.");
    expect(chamadas.at(-1)?.rota).toBe("POST /api/v1/lotes/:id/desfazer");
    expect(linha(banco.pessoas.find((p) => p.id === pessoas[0]!.id)!, "2027-01-01").equipe?.id).not.toBe(destino.id);
  });

  it("benefícios (F3) para 2 pessoas: VA e VT com 4 passagens a partir do mês seguinte", async () => {
    const user = userEvent.setup();
    const { banco, chamadas } = abrir();
    const t = await tabela();
    const cx = caixas(t);
    const nomes = cx.slice(0, 2).map((c) => c.getAttribute("aria-label")!.replace("Selecionar ", ""));
    const pessoas = nomes.map((n) => banco.pessoas.find((p) => p.nome === n)!);
    for (const c of cx.slice(0, 2)) await user.click(c);
    await user.click(screen.getByRole("button", { name: "Alterar campo…" }));
    const dlg = await screen.findByRole("dialog", { name: "Alterar campo" });
    await user.click(within(dlg).getByRole("button", { name: /^Campo/ }));
    await user.click(await screen.findByRole("option", { name: /^Benefícios/ }));
    expect(within(dlg).getByRole("textbox", { name: "A partir de" })).toHaveValue("01/01/2027");
    await user.click(within(dlg).getByRole("switch", { name: "VA" }));
    await user.click(within(dlg).getByRole("switch", { name: "VT" }));
    const passagens = within(dlg).getByRole("textbox", { name: "Passagens por dia" });
    await user.clear(passagens);
    await user.type(passagens, "4");
    await user.click(within(dlg).getByRole("button", { name: "Ver prévia" }));

    const prev = await screen.findByRole("dialog", { name: "Prévia das alterações" });
    expect(chamadas.find((c) => c.rota.endsWith("/lotes/previa"))?.corpo).toEqual({
      alteracao: {
        campo: "elegibilidade",
        valor: { va: true, vt: true, adiantamento: false, vt_passagens_dia: 4 },
        vigencia: { a_partir_de: "2027-01-01", tipo: "mudanca", motivo: null },
      },
      alvos: pessoas.map((p) => linha(p, HOJE).vinculo!.id),
    });
    expect(within(prev).getAllByText("VA · VT (4 por dia)")).toHaveLength(2);
    await user.click(within(prev).getByRole("button", { name: "Gravar 2 alterações" }));
    const res = await screen.findByRole("dialog", { name: "Alterações gravadas" });
    expect(within(res).getByText("2 alterações gravadas")).toBeInTheDocument();
    const v = pessoas[0]!.vinculos.find((x) => x.id === linha(pessoas[0]!, HOJE).vinculo!.id)!;
    expect(v.ficha?.elegibilidade.at(-1)).toMatchObject({ inicio: "2027-01-01", valor: { va: true, vt: true, vt_passagens_dia: 4, adiantamento: false } });
  });

  it("desfazer depois de outra edição é recusado e diz quem mudou", async () => {
    const user = userEvent.setup();
    const { banco } = abrir();
    const t = await tabela();
    const cx = caixas(t);
    for (const c of cx.slice(0, 2)) await user.click(c);
    const nomes = cx.slice(0, 2).map((c) => c.getAttribute("aria-label")!.replace("Selecionar ", ""));
    await user.click(screen.getByRole("button", { name: "Alterar campo…" }));
    const dlg = await screen.findByRole("dialog", { name: "Alterar campo" });
    const atual = linha(banco.pessoas.find((p) => p.nome === nomes[0])!, HOJE).cargo?.id;
    const outro = banco.cargos.find((c) => c.ativo && c.id !== atual)!;
    await user.click(within(dlg).getByRole("button", { name: /^Novo cargo/ }));
    await user.click(await screen.findByRole("option", { name: outro.nome }));
    await user.click(within(dlg).getByRole("button", { name: "Ver prévia" }));
    const prev = await screen.findByRole("dialog", { name: "Prévia das alterações" });
    await user.click(within(prev).getByRole("button", { name: /^Gravar \d alteraç/ }));
    const res = await screen.findByRole("dialog", { name: "Alterações gravadas" });

    // Alguém edita a primeira pessoa depois do lote.
    banco.pessoas.find((p) => p.nome === nomes[0])!.apelido = "Editada depois";
    await user.click(within(res).getByRole("button", { name: "Desfazer tudo" }));
    expect(await screen.findByText(`Não dá para desfazer: ${nomes[0]} foi alterado depois do lote (ou o lote já foi desfeito)`)).toBeInTheDocument();
    expect(screen.getByRole("dialog", { name: "Alterações gravadas" })).toBeInTheDocument();
  });

  it("item que mudou entre a prévia e o gravar fica de fora (conflito) e os outros gravam", async () => {
    const user = userEvent.setup();
    const { banco } = abrir();
    const t = await tabela();
    const cx = caixas(t);
    for (const c of cx.slice(0, 2)) await user.click(c);
    const nomes = cx.slice(0, 2).map((c) => c.getAttribute("aria-label")!.replace("Selecionar ", ""));
    const pessoas = nomes.map((n) => banco.pessoas.find((p) => p.nome === n)!);
    await user.click(screen.getByRole("button", { name: "Alterar campo…" }));
    const dlg = await screen.findByRole("dialog", { name: "Alterar campo" });
    const atuais = pessoas.map((p) => linha(p, HOJE).cargo?.id);
    const outro = banco.cargos.find((c) => c.ativo && !atuais.includes(c.id))!;
    await user.click(within(dlg).getByRole("button", { name: /^Novo cargo/ }));
    await user.click(await screen.findByRole("option", { name: outro.nome }));
    await user.click(within(dlg).getByRole("button", { name: "Ver prévia" }));
    const prev = await screen.findByRole("dialog", { name: "Prévia das alterações" });

    // Outra pessoa muda o cargo da primeira enquanto a prévia está aberta.
    const v = pessoas[0]!.vinculos.find((x) => x.id === linha(pessoas[0]!, HOJE).vinculo!.id)!;
    v.versoes.cargo++;
    await user.click(within(prev).getByRole("button", { name: "Gravar 2 alterações" }));
    const res = await screen.findByRole("dialog", { name: "Alterações gravadas" });
    expect(within(res).getByText("1 alteração gravada")).toBeInTheDocument();
    expect(within(res).getByText("1 ficou de fora")).toBeInTheDocument();
    expect(within(res).getByText(nomes[0]!)).toBeInTheDocument();
    expect(within(res).getByText(/mudou desde a prévia/)).toBeInTheDocument();
  });
});
