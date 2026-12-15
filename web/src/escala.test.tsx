// Calendário da escala (F2, fatia 2): mês × dias com as exceções (atestado que tira, extra que cobre), detalhe do
// plantão com as ações, "Registrar troca" com prévia e avisos, a Consulta só vê e o celular em lista. Dados fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { EscalaDia } from "@/api/escala";
import { App, criarApp } from "@/app";
import { iniciaisDe, nomeCurto } from "@/lib/escala-periodo";
import { rotasCalendario } from "@/teste/calendario-ficticio";
import { rotasEscala } from "@/teste/escala-ficticia";
import { criarBancoOcorrencias, rotasOcorrencias } from "@/teste/ocorrencias-ficticias";
import { criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-12";
const DIA_PADRAO = "2026-12-14";

const faixasDe = (id: string, nome: string, equipe: string | null, valor: string, extra: object[] = []) => ({
  pessoa: { id, nome, matricula: 1 },
  admissao: "2025-01-01",
  desligamento: null,
  departamento: null,
  equipe,
  faixas: [{ tipo: "escala", valor, equipe, vinculo_id: `v-${id}`, inicio: "2025-01-01", fim: null }, ...extra],
});
const FAIXAS_ESCALA = [
  faixasDe("x1", "Ana Plantonista", "PL1D", "Plantão 12x36 PL1D", [{ tipo: "ferias", valor: "Férias", equipe: null, vinculo_id: "v-x1", inicio: "2026-12-01", fim: "2026-12-10" }]),
  faixasDe("x2", "Beto Plantonista", "PL2N", "Plantão 12x36 PL2N"),
  faixasDe("x3", "Carla Expediente", null, "Expediente 5x2"),
];

function abrir(
  papel: "direcao" | "administrativo" | "consulta" = "administrativo",
  caminho: string | ((doente: string) => string) = "/escala?visao=mes",
  DIA = DIA_PADRAO,
  preparar?: (banco: ReturnType<typeof criarBanco>) => void,
) {
  const banco = criarBanco(HOJE);
  preparar?.(banco);
  const bo = criarBancoOcorrencias(banco);
  const escalaDia = (dia: string) =>
    (rotasEscala(banco, papel)["GET /api/v1/escala/:dia"]!(new Request(`http://x/api/v1/escala/${dia}`), { dia }) as { corpo: EscalaDia }).corpo;
  // Exceções conhecidas em 14/12: um atestado de 3 dias de alguém do diurno, coberto por um extra de alguém do noturno.
  const diurno = escalaDia(DIA).plantoes.find((p) => p.equipe.turno === "D")!;
  const noturnoVespera = escalaDia(`${DIA.slice(0, 8)}${String(Number(DIA.slice(8)) - 1).padStart(2, "0")}`).plantoes.find((p) => p.equipe.turno === "N")!;
  const doente = diurno.membros[0]!;
  const cobre = noturnoVespera.membros[0]!;
  const atestado = { id: "oc-t1", seq: 900, pessoa_id: doente.pessoa_id, origem: "manual", anexos: 0, versao: 1, excluida: false };
  bo.ocorrencias.push({ ...atestado, dados: { tipo_id: "to-atestado", inicio: DIA, fim: "2026-12-16", pessoa_id: doente.pessoa_id } });
  bo.ocorrencias.push({
    ...atestado,
    id: "oc-t2",
    seq: 901,
    pessoa_id: cobre.pessoa_id,
    dados: { tipo_id: "to-extra", inicio: DIA, pessoa_id: cobre.pessoa_id, cobre_ocorrencia_id: "oc-t1", extra: { modalidade: "interno_holerite" } },
  });
  const cal = rotasCalendario(banco, bo, papel);
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario(papel), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...rotasPessoas(banco, { papel }),
    ...rotasOcorrencias(banco, bo, papel),
    ...cal.rotas,
    "GET /api/v1/linha-do-tempo/faixas": () => ({ status: 200, corpo: { pessoas: FAIXAS_ESCALA } }),
  });
  render(<App app={criarApp(createMemoryHistory({ initialEntries: [typeof caminho === "string" ? caminho : caminho(doente.pessoa_id)] }))} />);
  return { diurno, noturnoVespera, doente, cobre, cal };
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const plantao = (codigo: string, dia: string) => screen.findByRole("button", { name: new RegExp(`^${codigo}, ${dia}: `) });

describe("calendário da escala", () => {
  it("o atestado tira a pessoa do plantão e o extra que cobre aparece; o detalhe diz quem saiu e quem entrou", async () => {
    const user = userEvent.setup();
    const { diurno, doente, cobre } = abrir();
    expect(await screen.findByRole("table", { name: "Escala de dez/2026" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Escala" })).toHaveAttribute("aria-current", "page");
    const botao = await plantao(diurno.equipe.codigo, "14/12");
    expect(botao).toHaveAccessibleName(/1 ausência, 1 extra$/);
    // Na linha da pessoa, o "A" de atestado nos três dias.
    const linha = screen.getByRole("rowheader", { name: doente.nome }).closest("tr")!;
    // 14/12 diz até quando; 16/12, o último dia, só "Atestado".
    expect(within(linha).getByText("Atestado até 16/12")).toBeInTheDocument();
    expect(within(linha).getByText("Atestado")).toBeInTheDocument();

    await user.click(botao);
    const dlg = await screen.findByRole("dialog", { name: `${diurno.equipe.codigo} · Diurno ${diurno.hora_inicio}–${diurno.hora_fim}` });
    expect(within(within(dlg).getByRole("region", { name: "Saíram" })).getByText(doente.nome).closest("li")).toHaveTextContent("Atestado até 16/12");
    expect(within(within(dlg).getByRole("region", { name: "Trabalham" })).getByText(cobre.nome).closest("li")).toHaveTextContent(`extra · cobrindo ${doente.nome}`);

    // "Lançar falta" reaproveita o lançamento simples, já com a data e o tipo.
    await user.click(within(dlg).getByRole("button", { name: "Lançar falta" }));
    expect(within(dlg).getByLabelText("Data")).toHaveValue("14/12/2026");
    expect(within(dlg).getByRole("button", { name: /^Tipo/ })).toHaveTextContent("Falta");
  });

  it("registrar troca: prévia com as duas pernas e o aviso de plantões seguidos; depois, a troca aparece no calendário", async () => {
    const user = userEvent.setup();
    const { diurno, noturnoVespera } = abrir();
    const a = diurno.membros[1]!;
    const b = noturnoVespera.membros[1]!;
    await user.click(await plantao(diurno.equipe.codigo, "14/12"));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Registrar troca" }));
    const form = await screen.findByRole("form", { name: "Registrar troca" });
    expect(within(form).getByLabelText("Plantão do dia")).toHaveValue("14/12/2026");
    await user.click(within(form).getByRole("button", { name: /^Quem cede o plantão/ }));
    await user.click(await screen.findByRole("option", { name: a.nome }));
    await user.click(within(form).getByRole("button", { name: /^Quem assume/ }));
    await user.click(await screen.findByRole("option", { name: b.nome }));

    const previa = await within(form).findByRole("region", { name: "Prévia da troca" });
    expect(await within(previa).findByText(new RegExp(`sai ${a.nome}, entra ${b.nome}`))).toBeInTheDocument();
    expect(within(previa).getByText(`${b.nome} fica com dois plantões seguidos (${noturnoVespera.equipe.codigo} e ${diurno.equipe.codigo}).`)).toBeInTheDocument();
    await user.click(within(form).getByRole("button", { name: "Registrar troca" }));
    expect(await screen.findByText("Troca registrada.")).toBeInTheDocument();
    await waitFor(async () => expect(await plantao(diurno.equipe.codigo, "14/12")).toHaveAccessibleName(/1 troca$/));
    const linha = screen.getByRole("rowheader", { name: a.nome }).closest("tr")!;
    expect(within(linha).getByText(`Troca com ${b.nome}`)).toBeInTheDocument();

    // "Desfazer" no aviso desfaz o lote (as duas pernas) e o plantão volta ao normal.
    await user.click(screen.getByRole("button", { name: "Desfazer" }));
    expect(await screen.findByText("Troca desfeita.")).toBeInTheDocument();
    await waitFor(async () => expect(await plantao(diurno.equipe.codigo, "14/12")).not.toHaveAccessibleName(/troca/));
  });

  it("a troca recusada pelo servidor diz o motivo na prévia e não deixa registrar", async () => {
    const user = userEvent.setup();
    const { diurno, noturnoVespera } = abrir();
    await user.click(await plantao(diurno.equipe.codigo, "14/12"));
    await user.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Registrar troca" }));
    const form = await screen.findByRole("form", { name: "Registrar troca" });
    // Quem cede precisa estar escalado no dia: alguém do noturno da véspera não está em 14/12.
    await user.click(within(form).getByRole("button", { name: /^Quem cede o plantão/ }));
    await user.click(await screen.findByRole("option", { name: noturnoVespera.membros[2]!.nome }));
    await user.click(within(form).getByRole("button", { name: /^Quem assume/ }));
    await user.click(await screen.findByRole("option", { name: diurno.membros[2]!.nome }));
    expect(await within(form).findByText(`${noturnoVespera.membros[2]!.nome} não está escalada em 14/12/2026`)).toBeInTheDocument();
    expect(within(form).getByRole("button", { name: "Registrar troca" })).toBeDisabled();
  });

  it("a Consulta vê o calendário e o detalhe, sem ações", async () => {
    const user = userEvent.setup();
    const { diurno } = abrir("consulta");
    await user.click(await plantao(diurno.equipe.codigo, "14/12"));
    const dlg = await screen.findByRole("dialog");
    // Sem ver saúde: o atestado aparece como ausência.
    expect(within(dlg).getByRole("region", { name: "Saíram" })).toHaveTextContent("Ausência");
    expect(within(dlg).queryByRole("button", { name: "Lançar falta" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Registrar troca" })).not.toBeInTheDocument();
  });

  it("Agora: quem tem atestado sai da lista e vai para \"Fora deste plantão\"; o extra que cobre entra com o selo", async () => {
    const { diurno, doente, cobre } = abrir("administrativo", "/agora", HOJE);
    const equipe = await screen.findByRole("list", { name: `Plantão ${diurno.equipe.codigo}` });
    expect(within(equipe).queryByText(doente.nome)).not.toBeInTheDocument();
    expect(within(equipe).getByText(cobre.nome).closest("li")).toHaveTextContent(`extra · cobrindo ${doente.nome}`);
    const fora = screen.getByRole("list", { name: "Fora deste plantão" });
    expect(within(fora).getByText(doente.nome).closest("li")).toHaveTextContent("Atestado até 16/12");
  });

  it("Perfil › Escala: o mês da pessoa, com o atestado nos dias de plantão e o link para o detalhe", async () => {
    const { doente, diurno } = abrir("administrativo", (id) => `/pessoas/${id}?aba=escala`);
    const mes = await screen.findByRole("list", { name: `Escala de ${doente.nome} em dez/2026` });
    expect(within(mes).getByText("14/12, Atestado até 16/12")).toBeInTheDocument();
    expect(within(mes).getByText(`12/12, trabalha (${diurno.equipe.codigo})`)).toBeInTheDocument();
    expect(within(mes).getByText("13/12, folga")).toBeInTheDocument();
    expect(within(mes).getByText("14/12, Atestado até 16/12").closest("a")).toHaveAttribute("href", expect.stringContaining("dia=2026-12-14"));
  });

  it("no celular, o mês vira uma lista por dia", async () => {
    vi.stubGlobal("matchMedia", (q: string) => ({ matches: q.includes("max-width"), media: q, addEventListener() {}, removeEventListener() {} }));
    const { diurno, doente } = abrir();
    const lista = await screen.findByRole("list", { name: "Escala de dez/2026" });
    const dia = within(lista).getByText("seg, 14/12").closest("li")!;
    expect(within(dia).getByRole("button", { name: new RegExp(`^${diurno.equipe.codigo}`) })).toHaveTextContent(`${doente.nome} · Atestado até 16/12`);
    expect(screen.queryByRole("table")).not.toBeInTheDocument();
  });

  it("é por dia por padrão: Diurno e Noturno, o atestado e o extra que cobre, e ‹ › trocam o dia", async () => {
    const user = userEvent.setup();
    const { diurno, doente, cobre } = abrir("administrativo", "/escala?dia=2026-12-14");
    const dia = await screen.findByRole("region", { name: "Diurno" });
    expect(screen.getByRole("region", { name: "Noturno" })).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "Dia" })).toBeChecked();
    expect(screen.getByText(/segunda-feira, 14 de dezembro/)).toBeInTheDocument();
    expect(within(dia).getByText(/\d+ no diurno/)).toBeInTheDocument();
    const grupo = within(dia).getByRole("region", { name: diurno.equipe.codigo });
    expect(within(grupo).getByText(doente.nome).closest("li")).toHaveTextContent("Atestado até 16/12");
    expect(within(dia).getByText(cobre.nome).closest("li")).toHaveTextContent(`extra, cobrindo ${doente.nome}`);

    await user.click(screen.getByRole("button", { name: "Dia seguinte" }));
    expect(await screen.findByText(/terça-feira, 15 de dezembro/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Escolher data" })).toHaveTextContent("15/12/2026");
  });

  it("ponto facultativo aparece com selo e não tira o dia útil; o feriado, sim", async () => {
    abrir("administrativo", "/escala?dia=2026-12-14", DIA_PADRAO, (b) => {
      b.feriados.push({ id: "fe-fac", data: "2026-12-14", nome: "Ponto facultativo fictício", abrangencia: "municipal", tipo: "facultativo", versao: 1 });
    });
    const dia = await screen.findByRole("region", { name: "Diurno" });
    expect(await screen.findByText("Ponto facultativo fictício")).toBeInTheDocument();
    expect(screen.getByText("facultativo")).toBeInTheDocument();
    // O expediente segue normal (segunda-feira útil): o grupo do 5x2 continua no diurno.
    expect(within(dia).getByRole("region", { name: "Expediente" })).toBeInTheDocument();
  });

  it("sem parâmetros abre hoje; Mês leva à grade", async () => {
    const user = userEvent.setup();
    abrir("administrativo", "/escala");
    expect(await screen.findByRole("region", { name: "Diurno" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Hoje" })).toBeDisabled();
    await user.click(screen.getByRole("radio", { name: "Mês" }));
    expect(await screen.findByRole("table", { name: "Escala de dez/2026" })).toBeInTheDocument();
  });

  it("semana: sete colunas com nomes e o que muda o dia; ‹ › andam a semana", async () => {
    const user = userEvent.setup();
    const { diurno, doente, cobre } = abrir("administrativo", "/escala?visao=semana&dia=2026-12-14");
    expect(await screen.findByText("14–20 dez/2026")).toBeInTheDocument();
    const dias = within(await screen.findByRole("group", { name: "Semana de 14/12" })).getAllByRole("listitem", { name: /\d{2}\/12$/ });
    expect(dias).toHaveLength(7);
    expect(dias[0]).toHaveAccessibleName("seg, 14/12");
    expect(dias[6]).toHaveAccessibleName("dom, 20/12");
    const seg = within(dias[0]!);
    const grupo = seg.getByRole("region", { name: `${diurno.equipe.codigo}, 14/12` });
    expect(within(grupo).getByText(nomeCurto(doente.nome)).closest("li")).toHaveTextContent("Atestado até 16/12");
    expect(within(grupo).getByText(nomeCurto(cobre.nome)).closest("li")).toHaveTextContent("extra, no lugar de");
    await user.click(screen.getByRole("button", { name: "Próximo período" }));
    expect(await screen.findByText("21–27 dez/2026")).toBeInTheDocument();
  });

  it("quinzena: a grade com as iniciais na célula; muda de 1–15 para 16–31", async () => {
    const user = userEvent.setup();
    const { doente } = abrir("administrativo", "/escala?visao=quinzena&dia=2026-12-14");
    const tabela = await screen.findByRole("table", { name: "Escala de 1–15 dez/2026" });
    const linha = within(tabela).getByRole("rowheader", { name: doente.nome }).closest("tr")!;
    expect(within(linha).getByText("Atestado até 16/12")).toBeInTheDocument();
    expect(within(linha).getAllByText(iniciaisDe(doente.nome), { ignore: ".sr-only" }).length).toBeGreaterThan(0);
    await user.click(screen.getByRole("button", { name: "Próximo período" }));
    expect(await screen.findByRole("table", { name: "Escala de 16–31 dez/2026" })).toBeInTheDocument();
  });

  it("linha do tempo: o Gantt da escala, agrupado por plantão, com o expediente no fim", async () => {
    abrir("administrativo", "/escala?visao=linha");
    const grupo1 = await screen.findByRole("group", { name: "PL1D" });
    expect(within(grupo1).getByText("Ana Plantonista")).toBeInTheDocument();
    expect(within(grupo1).getByRole("img", { name: /^Férias · Férias/ })).toBeInTheDocument();
    expect(screen.getByRole("group", { name: "PL2N" })).toBeInTheDocument();
    const nomes = screen.getAllByRole("group").map((g) => g.getAttribute("aria-label"));
    expect(nomes.at(-1) === "Linha do tempo da escala" ? nomes.at(-2) : nomes.at(-1)).toBe("Expediente");
  });
});
