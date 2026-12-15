// Quadro (F1, fatia 4a; D35): montagem das colunas por plantão e por departamento, filtros e mover pelo teclado com
// confirmação e Desfazer.
// Só dados fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { MembroQuadro, QuadroVista } from "@/api/quadro";
import { App, criarApp } from "@/app";
import { filtrarQuadro, montarQuadro, movimentoValido, opcoesDoQuadro } from "@/lib/quadro";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-07";

const membro = (id: string, nome: string, departamento: string | null, lider = false): MembroQuadro => ({
  pessoa_id: id,
  vinculo_id: `v-${id}`,
  nome,
  apelido: null,
  iniciais: nome.slice(0, 2).toUpperCase(),
  matricula: Number(id.slice(1)),
  cargo: "Cuidador(a)",
  departamento,
  departamento_id: departamento ? `d-${departamento}` : null,
  lider,
  tipo_escala: "plantao_12x36",
  versao_escala: `ve-${id}-1`,
  versao_departamento: `vd-${id}-1`,
});

const equipe = (id: string, codigo: string, membros: MembroQuadro[]) => ({
  equipe_id: id,
  codigo,
  nome: null,
  turno: "D" as const,
  hora_inicio: "07:00",
  hora_fim: "19:00",
  lider_pessoa_id: membros.find((m) => m.lider)?.pessoa_id ?? null,
  versao_lideres: `vl-${id}-1`,
  membros,
});

/** Quadro fictício: PL1D com líder e uma pessoa, PL2D vazia e uma pessoa sem equipe. */
const quadroFicticio = (): QuadroVista => ({
  data: HOJE,
  agrupar: "plantao",
  departamentos: [],
  sem_departamento: [],
  equipes: [equipe("e1", "PL1D", [membro("p2", "Ana Fictícia", "Enfermagem"), membro("p1", "Bruna Fictícia", "Cuidados", true)]), equipe("e2", "PL2D", [])],
  sem_equipe: [membro("p3", "Caio Fictício", null)],
});

/** Por departamento: Cuidados (responsável Bruna), Enfermagem, Cozinha vazia, Lavanderia desativada com gente, e Caio sem. */
const quadroPorDepartamento = (): QuadroVista => {
  const dep = (nome: string, membros: MembroQuadro[], extra: Partial<QuadroVista["departamentos"][number]> = {}) => ({
    departamento_id: `d-${nome}`,
    nome,
    ordem: null,
    ativo: true,
    responsavel_pessoa_id: null,
    responsavel_nome: null,
    membros,
    ...extra,
  });
  return {
    data: HOJE,
    agrupar: "departamento",
    equipes: [],
    sem_equipe: [],
    departamentos: [
      dep("Cuidados", [membro("p1", "Bruna Fictícia", "Cuidados", true)], { responsavel_pessoa_id: "p1", responsavel_nome: "Bruna Fictícia" }),
      dep("Enfermagem", [membro("p2", "Ana Fictícia", "Enfermagem")]),
      dep("Cozinha", []),
      dep("Lavanderia", [membro("p4", "Dora Fictícia", "Lavanderia")], { ativo: false }),
    ],
    sem_departamento: [membro("p3", "Caio Fictício", null)],
  };
};

describe("montarQuadro por departamento", () => {
  it("uma coluna por departamento, vazia e desativada incluídas, e Sem departamento no fim; sem líder", () => {
    const q = montarQuadro(quadroPorDepartamento());
    expect(q.map((c) => c.codigo)).toEqual(["Cuidados", "Enfermagem", "Cozinha", "Lavanderia", "Sem departamento"]);
    expect(q[0]!.responsavel).toBe("Bruna Fictícia");
    expect(q[0]!.lider).toBeNull();
    expect(q[0]!.membros.map((m) => m.nome)).toEqual(["Bruna Fictícia"]);
    expect(q[3]!.ativo).toBe(false);
    expect(q[4]!.membros.map((m) => m.nome)).toEqual(["Caio Fictício"]);
  });

  it("trocar de departamento vale para outro ativo e para Sem departamento; não para o próprio nem o desativado", () => {
    const q = montarQuadro(quadroPorDepartamento());
    const ana = q[1]!.membros[0]!;
    expect(movimentoValido({ tipo: "departamento", cartao: ana, destino: q[2]! })).toBe(true);
    expect(movimentoValido({ tipo: "departamento", cartao: ana, destino: q[4]! })).toBe(true);
    expect(movimentoValido({ tipo: "departamento", cartao: ana, destino: q[1]! })).toBe(false);
    expect(movimentoValido({ tipo: "departamento", cartao: ana, destino: q[3]! })).toBe(false);
  });
});

describe("montarQuadro", () => {
  it("uma coluna por equipe, a líder no topo, equipe vazia e Sem equipe no fim", () => {
    const q = montarQuadro(quadroFicticio());
    expect(q.map((c) => c.codigo)).toEqual(["PL1D", "PL2D", "Sem plantão"]);
    expect(q[0]!.lider?.nome).toBe("Bruna Fictícia");
    expect(q[0]!.membros.map((m) => m.nome)).toEqual(["Ana Fictícia"]);
    expect(q[1]!.membros).toEqual([]); // equipe vazia continua, para servir de destino
    expect(q[2]!.membros.map((m) => m.nome)).toEqual(["Caio Fictício"]);
  });

  it("departamentos diferentes têm cores diferentes, e os filtros saem do quadro", () => {
    const q = montarQuadro(quadroFicticio());
    expect(q[0]!.lider!.departamento!.matiz).not.toBe(q[0]!.membros[0]!.departamento!.matiz);
    expect(opcoesDoQuadro(q)).toEqual({ departamentos: ["Cuidados", "Enfermagem"], cargos: ["Cuidador(a)"] });
  });

  it("filtra cartões sem sumir com as colunas", () => {
    const q = filtrarQuadro(montarQuadro(quadroFicticio()), { departamento: "Enfermagem" });
    expect(q).toHaveLength(3);
    expect(q[0]!.lider).toBeNull();
    expect(q[0]!.membros.map((m) => m.nome)).toEqual(["Ana Fictícia"]);
    expect(filtrarQuadro(montarQuadro(quadroFicticio()), { busca: "#3" }).flatMap((c) => c.membros.map((m) => m.nome))).toEqual(["Caio Fictício"]);
  });

  it("soltar na própria equipe ou em Sem equipe não é movimento", () => {
    const q = montarQuadro(quadroFicticio());
    const ana = q[0]!.membros[0]!;
    expect(movimentoValido({ tipo: "equipe", cartao: ana, destino: q[0]! })).toBe(false);
    expect(movimentoValido({ tipo: "equipe", cartao: ana, destino: q[2]! })).toBe(false);
    expect(movimentoValido({ tipo: "equipe", cartao: ana, destino: q[1]! })).toBe(true);
    expect(movimentoValido({ tipo: "lider", cartao: ana, destino: q[0]! })).toBe(true);
    expect(movimentoValido({ tipo: "lider", cartao: q[0]!.lider!, destino: q[0]! })).toBe(false);
  });
});

describe("tela do quadro", () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
  });
  afterEach(() => vi.useRealTimers());

  function abrir(caminho: string) {
    const envios: { chave: string | null; corpo: Record<string, unknown> }[] = [];
    let q = quadroFicticio();
    let qd = quadroPorDepartamento();
    servidorFalso({
      "GET /health/ready": pronto,
      "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario("direcao"), foto: null } }),
      "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
      "GET /api/v1/quadro": (req) => ({ status: 200, corpo: new URL(req.url).searchParams.get("agrupar") === "departamento" ? qd : q }),
      "POST /api/v1/quadro/movimentos": async (req) => {
        const corpo = (await req.json()) as Record<string, any>;
        envios.push({ chave: req.headers.get("Idempotency-Key"), corpo });
        if (corpo.acao === "departamento") {
          const m = [...qd.departamentos.flatMap((d) => d.membros), ...qd.sem_departamento].find((x) => x.vinculo_id === corpo.vinculo_id)!;
          const novo = { ...m, departamento_id: corpo.departamento_id, versao_departamento: `${m.versao_departamento}+` };
          qd = {
            ...qd,
            sem_departamento: [...qd.sem_departamento.filter((x) => x !== m), ...(corpo.departamento_id ? [] : [novo])],
            departamentos: qd.departamentos.map((d) => ({
              ...d,
              membros: [...d.membros.filter((x) => x !== m), ...(d.departamento_id === corpo.departamento_id ? [novo] : [])],
            })),
          };
          return { status: 201, corpo: qd };
        }
        const todos = [...q.equipes.flatMap((e) => e.membros), ...q.sem_equipe];
        if (corpo.acao === "escala") {
          const m = todos.find((x) => x.vinculo_id === corpo.vinculo_id)!;
          q = {
            ...q,
            sem_equipe: q.sem_equipe.filter((x) => x !== m),
            equipes: q.equipes.map((e) => ({
              ...e,
              membros: [...e.membros.filter((x) => x !== m), ...(e.equipe_id === corpo.valor.equipe_id ? [{ ...m, versao_escala: `${m.versao_escala}+` }] : [])],
            })),
          };
        }
        return { status: 201, corpo: q };
      },
    });
    const app = criarApp(createMemoryHistory({ initialEntries: [caminho] }));
    render(<App app={app} />);
    return { app, envios };
  }

  it("Tela cheia: controles num painel recolhível, Esc sai; sem 'Novo funcionário' repetido", async () => {
    const user = userEvent.setup();
    abrir("/pessoas?aba=quadro&quadro=organograma");
    await screen.findByText(/^\d+%$/);
    expect(screen.queryByRole("button", { name: "Novo funcionário" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Tela cheia" }));
    const cheia = await screen.findByRole("dialog", { name: "Quadro em tela cheia" });
    expect(within(cheia).getByRole("radio", { name: "Colunas" })).toBeInTheDocument();
    expect(within(cheia).getByRole("searchbox", { name: "Buscar no quadro" })).toBeInTheDocument();
    expect(within(cheia).getByText(/^\d+%$/)).toBeInTheDocument();
    await user.click(within(cheia).getByRole("button", { name: "Recolher controles" }));
    expect(within(cheia).queryByRole("searchbox", { name: "Buscar no quadro" })).not.toBeInTheDocument();
    await user.click(within(cheia).getByRole("button", { name: "Mostrar controles" }));
    expect(within(cheia).getByRole("searchbox", { name: "Buscar no quadro" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Quadro em tela cheia" })).not.toBeInTheDocument());
    await user.click(screen.getByRole("button", { name: "Tela cheia" }));
    await user.click(await screen.findByRole("button", { name: "Sair da tela cheia" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Quadro em tela cheia" })).not.toBeInTheDocument());
  });

  it("Lista e Quadro trocam pela aba, e o organograma tem zoom", async () => {
    const user = userEvent.setup();
    const { app } = abrir("/pessoas?aba=quadro&agrupar=plantao");
    await screen.findByRole("list", { name: "Plantões" });
    await user.click(screen.getByRole("radio", { name: "Organograma" }));
    await waitFor(() => expect(app.router.state.location.search).toMatchObject({ aba: "quadro", quadro: "organograma" }));
    const zoom = await screen.findByText(/^\d+%$/);
    const antes = parseInt(zoom.textContent!);
    await user.click(screen.getByRole("button", { name: "Aproximar" }));
    expect(parseInt(zoom.textContent!)).toBeGreaterThan(antes);
    await user.click(screen.getByRole("radio", { name: "Lista" }));
    await waitFor(() => expect(app.router.state.location.search).not.toHaveProperty("aba"));
  });

  it("move pelo teclado: Mover para…, confirma a data e o tipo, e Desfazer volta como correção", async () => {
    const user = userEvent.setup();
    const { envios } = abrir("/pessoas?aba=quadro&agrupar=plantao");
    const lista = await screen.findByRole("list", { name: "Plantões" });
    const pl1d = within(lista).getByRole("listitem", { name: "PL1D" });
    within(pl1d).getByRole("button", { name: "Mover Ana Fictícia para…" }).focus();
    await user.keyboard("{Enter}");
    await user.click(await screen.findByRole("menuitem", { name: "PL2D" }));

    const dlg = await screen.findByRole("dialog", { name: "Mover Ana Fictícia" });
    expect(within(dlg).getByText("PL1D")).toBeInTheDocument();
    await user.click(within(dlg).getByRole("radio", { name: "Correção" }));
    await user.type(within(dlg).getByRole("textbox", { name: "Motivo (opcional)" }), "Lançada na equipe errada");
    expect(envios).toEqual([]); // nada muda sem confirmar
    await user.click(within(dlg).getByRole("button", { name: "Confirmar" }));

    await waitFor(() => expect(envios).toHaveLength(1));
    expect(envios[0]!.chave).toBeTruthy();
    expect(envios[0]!.corpo).toEqual({
      acao: "escala",
      vinculo_id: "v-p2",
      valor: { tipo: "plantao_12x36", equipe_id: "e2" },
      a_partir_de: HOJE,
      tipo: "correcao",
      motivo: "Lançada na equipe errada",
      versao: "ve-p2-1",
    });
    await screen.findByText("Ana Fictícia está em PL2D a partir de 07/12/2026.");
    await waitFor(() => expect(within(screen.getByRole("listitem", { name: "PL2D" })).getByText("Ana Fictícia")).toBeInTheDocument());

    await user.click(screen.getByRole("button", { name: "Desfazer" }));
    await screen.findByText("Desfeito.");
    expect(envios[1]!.corpo).toMatchObject({ acao: "escala", valor: { equipe_id: "e1" }, tipo: "correcao", motivo: "Desfeito no quadro", versao: "ve-p2-1+" });
    expect(envios[1]!.chave).not.toBe(envios[0]!.chave);
  });

  it("pelo mesmo menu, \"Trocar um plantão…\" abre a troca já com a pessoa", async () => {
    const user = userEvent.setup();
    abrir("/pessoas?aba=quadro&agrupar=plantao");
    const lista = await screen.findByRole("list", { name: "Plantões" });
    within(within(lista).getByRole("listitem", { name: "PL1D" })).getByRole("button", { name: "Mover Ana Fictícia para…" }).focus();
    await user.keyboard("{Enter}");
    await user.click(await screen.findByRole("menuitem", { name: "Trocar um plantão…" }));
    const form = await screen.findByRole("form", { name: "Registrar troca" });
    expect(within(form).getByRole("button", { name: /^Quem cede o plantão/ })).toHaveTextContent("Ana Fictícia");
  });

  it("quem vem de Sem equipe é avisado de que a escala vira plantão, e cancelar não envia nada", async () => {
    const user = userEvent.setup();
    const { envios } = abrir("/pessoas?aba=quadro&agrupar=plantao");
    await user.click(await screen.findByRole("button", { name: "Mover Caio Fictício para…" }));
    await user.click(await screen.findByRole("menuitem", { name: "PL2D" }));
    const dlg = await screen.findByRole("dialog", { name: "Mover Caio Fictício" });
    expect(within(dlg).getByText(/A escala passa a ser plantão 12x36 em PL2D/)).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(envios).toEqual([]);
  });

  it("por departamento é o padrão: mover pelo teclado, confirmar e Desfazer volta como correção", async () => {
    const user = userEvent.setup();
    const { envios, app } = abrir("/pessoas?aba=quadro");
    const lista = await screen.findByRole("list", { name: "Departamentos" });
    expect(within(lista).getByRole("listitem", { name: "Cuidados" })).toHaveTextContent("Responsável: Bruna Fictícia");
    within(within(lista).getByRole("listitem", { name: "Enfermagem" })).getByRole("button", { name: "Mover Ana Fictícia para…" }).focus();
    await user.keyboard("{Enter}");
    expect(screen.queryByRole("menuitem", { name: "Lavanderia" })).not.toBeInTheDocument(); // desativado não recebe
    await user.click(await screen.findByRole("menuitem", { name: "Cozinha" }));
    const dlg = await screen.findByRole("dialog", { name: "Mover Ana Fictícia" });
    expect(dlg).toHaveTextContent("Mover Ana Fictícia de Enfermagem para Cozinha a partir de:");
    await user.click(within(dlg).getByRole("button", { name: "Confirmar" }));
    await waitFor(() => expect(envios).toHaveLength(1));
    expect(envios[0]!.corpo).toEqual({
      acao: "departamento",
      vinculo_id: "v-p2",
      departamento_id: "d-Cozinha",
      a_partir_de: HOJE,
      tipo: "mudanca",
      motivo: null,
      versao: "vd-p2-1",
    });
    await screen.findByText("Ana Fictícia está em Cozinha a partir de 07/12/2026.");
    await waitFor(() => expect(within(screen.getByRole("listitem", { name: "Cozinha" })).getByText("Ana Fictícia")).toBeInTheDocument());
    await user.click(screen.getByRole("button", { name: "Desfazer" }));
    await screen.findByText("Desfeito.");
    expect(envios[1]!.corpo).toMatchObject({ acao: "departamento", departamento_id: "d-Enfermagem", tipo: "correcao", motivo: "Desfeito no quadro", versao: "vd-p2-1+" });

    await user.click(screen.getByRole("radio", { name: "Plantão" }));
    await waitFor(() => expect(app.router.state.location.search).toMatchObject({ aba: "quadro", agrupar: "plantao" }));
    expect(await screen.findByRole("list", { name: "Plantões" })).toBeInTheDocument();
  });

  it("tornar líder pelo menu manda a versão dos líderes lida", async () => {
    const user = userEvent.setup();
    const { envios } = abrir("/pessoas?aba=quadro&agrupar=plantao");
    await user.click(await screen.findByRole("button", { name: "Mover Ana Fictícia para…" }));
    await user.click(await screen.findByRole("menuitem", { name: "Tornar líder de PL1D" }));
    const dlg = await screen.findByRole("dialog", { name: "Tornar Ana Fictícia líder" });
    expect(dlg).toHaveTextContent("no lugar de Bruna Fictícia");
    await user.click(within(dlg).getByRole("button", { name: "Confirmar" }));
    await waitFor(() => expect(envios).toHaveLength(1));
    expect(envios[0]!.corpo).toEqual({ acao: "lider", equipe_id: "e1", pessoa_id: "p2", a_partir_de: HOJE, tipo: "mudanca", motivo: null, versao: "vl-e1-1" });
  });
});
