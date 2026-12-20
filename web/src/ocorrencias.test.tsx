// Ocorrências (F2): lista do mês agrupada por dia com "Em andamento" recolhido, popup de lançar e editar (prévia de
// impacto, extras D31, duplicata, anexo) e desfazer. Só dados fictícios; nunca valores de VA/VT/folha.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { formatarReais } from "@/componentes/pessoas/edicao";
import { criarBancoOcorrencias, rotasOcorrencias } from "@/teste/ocorrencias-ficticias";
import { criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-07";

function abrir(caminho = "/ocorrencias", papel: "direcao" | "administrativo" | "consulta" = "administrativo") {
  const banco = criarBanco(HOJE);
  const bo = criarBancoOcorrencias(banco);
  const rotas = { ...rotasPessoas(banco, { papel }), ...rotasOcorrencias(banco, bo, papel) };
  const corpos: Array<{ rota: string; corpo: unknown }> = [];
  for (const rota of ["POST /api/v1/ocorrencias", "PUT /api/v1/ocorrencias/:id"]) {
    const m = rotas[rota]!;
    rotas[rota] = async (req, p) => {
      corpos.push({ rota, corpo: await req.clone().json() });
      return m(req, p);
    };
  }
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario(papel), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...rotas,
  });
  const app = criarApp(createMemoryHistory({ initialEntries: [caminho] }));
  render(<App app={app} />);
  return { banco, bo, corpos, app };
}

// A grade (Perfil › Ocorrências) continua com a linha de entrada.
const grade = async (nome: RegExp | string = /^Ocorrências de/) => {
  const g = await screen.findByRole("grid", { name: nome });
  await waitFor(() => expect(g).not.toHaveAttribute("aria-busy"));
  return g;
};
const entrada = () => screen.getByRole("row", { name: "Nova ocorrência" });

/** Espera a lista do mês (listas por dia) aparecer. */
const lista = async () => {
  await waitFor(() => expect(screen.queryAllByRole("list", { name: /^Ocorrências de \d\d\/\d\d$/ }).length + screen.queryAllByText(/^Nenhuma ocorrência em /).length + screen.queryAllByRole("button", { name: /em andamento/ }).length).toBeGreaterThan(0));
};
/** Clicar na linha abre o detalhe; a edição vem do "Editar" dele. */
const detalhe = async () => screen.findByRole("dialog", { name: "Detalhe da ocorrência" });
async function editarPelaLinha(user: ReturnType<typeof userEvent.setup>, linha: RegExp) {
  await user.click(await screen.findByRole("button", { name: linha }));
  await user.click(within(await detalhe()).getByRole("button", { name: "Editar" }));
  return screen.findByRole("dialog", { name: "Ocorrência" });
}
const novo = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.click(await screen.findByRole("button", { name: "Nova ocorrência" }));
  return screen.findByRole("dialog", { name: "Nova ocorrência" });
};
async function escolherTipo(user: ReturnType<typeof userEvent.setup>, dlg: HTMLElement, nome: string) {
  await user.click(within(dlg).getByRole("button", { name: /^Tipo/ }));
  await user.click(await screen.findByRole("option", { name: nome }));
}
async function escolherPessoa(user: ReturnType<typeof userEvent.setup>, dlg: HTMLElement, nome: string) {
  await user.type(within(dlg).getByRole("combobox", { name: "Pessoa" }), nome.split(" ")[0]!);
  await user.click(await screen.findByRole("option", { name: new RegExp(`^${nome}`) }));
}
async function data(user: ReturnType<typeof userEvent.setup>, dlg: HTMLElement, rotulo: string, texto: string) {
  const campo = within(dlg).getByLabelText(rotulo);
  await user.clear(campo);
  await user.type(campo, texto);
  await user.tab();
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => vi.useRealTimers());


describe("lista de ocorrências", () => {
  it("lista o mês por dia; o que começou antes fica em \"Em andamento\", recolhido, com o impacto por competência", async () => {
    const user = userEvent.setup();
    abrir();
    await lista();
    expect(screen.getByRole("heading", { name: "Ocorrências de dez/2026" })).toBeInTheDocument();
    expect(screen.queryByText(/VA|VT/)).not.toBeInTheDocument();
    // O atestado de novembro que continua em dezembro está no grupo recolhido.
    const grupo = screen.getByRole("button", { name: /\d+ em andamento/ });
    expect(grupo).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByText(/^nov: \d+ · dez: \d+$/)).not.toBeInTheDocument();
    await user.click(grupo);
    const em = await screen.findByRole("list", { name: "Ocorrências em andamento" });
    expect(within(em).getByText(/^nov: \d+ · dez: \d+$/)).toBeInTheDocument();
    // O ano só aparece quando difere da competência.
    expect(screen.queryByText(/\/2\d$/)).not.toBeInTheDocument();
  });

  it("afastamento aberto mostra \"sem volta\" e o aviso neutro, sem alerta", async () => {
    const user = userEvent.setup();
    const { bo, banco } = abrir();
    const tipo = banco.tiposOcorrencia.find((t) => t.efeito === "afastamento" && t.ativo)!;
    await lista();
    const dlg = await novo(user);
    await escolherPessoa(user, dlg, banco.pessoas[0]!.nome);
    await escolherTipo(user, dlg, tipo.nome);
    await user.click(within(dlg).getByRole("radio", { name: "Sem volta" }));
    expect(await within(dlg).findByText("Afastado: fora da escala, benefícios e folha.")).toBeInTheDocument();
    expect(within(dlg).queryByText(/Sem data de volta/)).not.toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: "Lançar" }));
    await screen.findByText("Ocorrência lançada.");
    await waitFor(() => expect(bo.ocorrencias.some((o) => o.dados.tipo_id === tipo.id && !o.dados.fim)).toBe(true));
    expect((await screen.findAllByText(/→ sem volta$/)).length).toBeGreaterThan(0);
  });

  it("popup: lança atestado cruzando o mês, com a prévia do impacto antes de salvar", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("/ocorrencias?competencia=2026-11");
    await lista();
    const dlg = await novo(user);
    await escolherPessoa(user, dlg, "Bruno Exemplo");
    await escolherTipo(user, dlg, "Atestado");
    await data(user, dlg, "Início", "24/11/2026");
    await data(user, dlg, "Até (opcional)", "03/12/2026");
    expect(await within(dlg).findByText(/^\d plantões: .*\/11, .*\/12/)).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: "Lançar" }));
    await screen.findByText("Ocorrência lançada.");
    expect(corpos.at(-1)).toEqual({
      rota: "POST /api/v1/ocorrencias",
      corpo: expect.objectContaining({ pessoa_id: "p-02", tipo_id: "to-atestado", inicio: "2026-11-24", fim: "2026-12-03", extra: null }),
    });
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Nova ocorrência" })).not.toBeInTheDocument());
  });

  it("popup: extra externo de emergência com pessoa nova: valor padrão do parâmetro e motivo quando muda", async () => {
    const user = userEvent.setup();
    const { corpos, bo } = abrir();
    await lista();
    const dlg = await novo(user);
    await data(user, dlg, "Início", "06/12/2026");
    await user.type(within(dlg).getByRole("combobox", { name: "Pessoa" }), "Zélia Nova Externa");
    await user.click(await screen.findByRole("option", { name: "Nova pessoa externa: Zélia Nova Externa" }));
    const extra = screen.getByRole("group", { name: "Dados do extra" });
    expect(within(extra).getByRole("radio", { name: "Emergência" })).toHaveAttribute("aria-checked", "true");
    expect(within(extra).getByLabelText("Valor (PIX)")).toHaveValue(formatarReais(15000));
    const externo = screen.getByRole("group", { name: "Nova pessoa externa" });
    await user.type(within(externo).getByLabelText("Telefone"), "00 0000-0000");
    await user.type(within(externo).getByLabelText("Chave PIX"), "chave-ficticia-zelia");
    await user.clear(within(extra).getByLabelText("Valor (PIX)"));
    await user.type(within(extra).getByLabelText("Valor (PIX)"), "180");
    await user.click(within(dlg).getByRole("button", { name: "Lançar" }));
    expect((await screen.findAllByText(/O valor é diferente do padrão: informe o motivo\./)).length).toBeGreaterThan(0);
    await user.type(within(extra).getByLabelText("Motivo do valor diferente"), "Chamado de madrugada");
    await user.click(within(dlg).getByRole("button", { name: "Lançar" }));
    await screen.findByText("Ocorrência lançada.");
    expect(corpos.at(-1)!.corpo).toEqual(
      expect.objectContaining({
        pessoa_id: null,
        tipo_id: "to-extra",
        inicio: "2026-12-06",
        extra: { modalidade: "externo_emergencia", turno: "D", valor_centavos: 18000, valor_motivo: "Chamado de madrugada", pagamento: "a_pagar", pago_em: null },
        externo_novo: { nome: "Zélia Nova Externa", telefone: "00 0000-0000", pix_chave: "chave-ficticia-zelia" },
      }),
    );
    expect(bo.externos.map((e) => e.nome)).toEqual(["Zélia Nova Externa"]);
  });

  it("popup: extra antes da vigência do padrão pede o valor; editar devolve o turno lido", async () => {
    const user = userEvent.setup();
    const { corpos, banco } = abrir("/ocorrencias?competencia=2025-12");
    await lista();
    const nome = banco.pessoas[2]!.nome;
    const dlg = await novo(user);
    await data(user, dlg, "Início", "10/12/2025");
    await escolherPessoa(user, dlg, nome);
    await escolherTipo(user, dlg, "Extra");
    const extra = await screen.findByRole("group", { name: "Dados do extra" });
    expect(within(extra).getByLabelText("Valor (PIX)")).toHaveValue("");
    expect(within(extra).getByText(/Sem valor padrão nesta data/)).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: "Lançar" }));
    expect((await screen.findAllByText(/Não há valor padrão nesta data: informe o valor\./)).length).toBeGreaterThan(0);
    await user.type(within(extra).getByLabelText("Valor (PIX)"), "120");
    expect(within(extra).queryByLabelText("Motivo do valor diferente")).not.toBeInTheDocument();
    await user.click(within(extra).getByRole("radio", { name: "Noite" }));
    await user.click(within(dlg).getByRole("button", { name: "Lançar" }));
    await screen.findByText("Ocorrência lançada.");
    expect(corpos.at(-1)!.corpo).toEqual(
      expect.objectContaining({ inicio: "2025-12-10", extra: { modalidade: "interno_por_fora", turno: "N", valor_centavos: 12000, pagamento: "a_pagar", pago_em: null } }),
    );

    // Na alteração, o turno lido volta junto (omitir apagaria).
    const edicao = await editarPelaLinha(user, new RegExp(`^Extra de ${nome}`));
    const painel = within(edicao).getByRole("group", { name: "Dados do extra" });
    expect(within(painel).getByRole("radio", { name: "Noite" })).toHaveAttribute("aria-checked", "true");
    await user.clear(within(painel).getByLabelText("Valor (PIX)"));
    await user.type(within(painel).getByLabelText("Valor (PIX)"), "130");
    await user.click(within(edicao).getByRole("button", { name: "Salvar" }));
    await waitFor(() => expect((corpos.at(-1)!.corpo as { extra?: unknown }).extra).toMatchObject({ turno: "N", valor_centavos: 13000 }));
  });

  it("popup: duplicata provável avisa e só lança com \"Lançar mesmo assim\"", async () => {
    const user = userEvent.setup();
    const { corpos, banco } = abrir();
    await lista();
    const nome = banco.pessoas[1]!.nome;
    const dlg = await novo(user);
    await data(user, dlg, "Início", "03/12/2026");
    await escolherPessoa(user, dlg, nome);
    await escolherTipo(user, dlg, "Falta");
    // Sem esperar a prévia: a checagem de duplicata não pode usar a prévia de outra linha.
    await user.click(within(dlg).getByRole("button", { name: "Lançar" }));
    expect(await screen.findByText(`Já existe Falta de ${nome} em 03/12.`)).toBeInTheDocument();
    expect(corpos).toHaveLength(0);
    await user.click(screen.getByRole("button", { name: "Lançar mesmo assim" }));
    await screen.findByText("Ocorrência lançada.");
    expect(corpos).toHaveLength(1);
  });

  it("clicar num item abre o detalhe; Editar abre a edição, Cancelar fecha sem gravar; Excluir confirma e tem Desfazer", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir();
    await lista();
    const dlg = await editarPelaLinha(user, /^Anotação de /);
    expect(within(dlg).getByRole("button", { name: "Salvar" })).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Ocorrência" })).not.toBeInTheDocument());
    expect(corpos).toHaveLength(0);

    await user.click(await screen.findByRole("button", { name: /^Anotação de / }));
    const det = await detalhe();
    await user.click(within(det).getByRole("button", { name: "Excluir" }));
    // Pede confirmação antes de excluir; "Voltar" desiste.
    await user.click(within(det).getByRole("button", { name: "Voltar" }));
    expect(within(det).getByRole("button", { name: "Editar" })).toBeInTheDocument();
    await user.click(within(det).getByRole("button", { name: "Excluir" }));
    await user.click(within(det).getByRole("button", { name: "Confirmar exclusão" }));
    await screen.findByText(/^Anotação de .* excluída\.$/);
    await waitFor(() => expect(screen.queryByRole("button", { name: /^Anotação de / })).not.toBeInTheDocument());
    await user.click(screen.getByRole("button", { name: "Desfazer" }));
    await screen.findByText("Exclusão desfeita.");
    expect(await screen.findByRole("button", { name: /^Anotação de / })).toBeInTheDocument();
  });

  it("o detalhe mostra a pessoa, o período, a origem e leva à pessoa; quem só lê não vê Editar", async () => {
    const user = userEvent.setup();
    const { banco } = abrir("/ocorrencias", "consulta");
    await lista();
    await user.click(await screen.findByRole("button", { name: /^Anotação de / }));
    const det = await detalhe();
    expect(within(det).getByText("Origem").nextSibling).toHaveTextContent(/Lançada aqui|Importada|Planilha antiga|Ponto/);
    expect(within(det).getByText("Período")).toBeInTheDocument();
    expect(within(det).queryByRole("button", { name: "Editar" })).not.toBeInTheDocument();
    expect(within(det).queryByRole("button", { name: "Excluir" })).not.toBeInTheDocument();
    expect(within(det).getByRole("button", { name: "Ver pessoa" })).toBeInTheDocument();
    expect(banco.pessoas.length).toBeGreaterThan(0);
  });

  it("Ocorrências de [nome] filtra a lista pela pessoa, com chip na URL; o chip tira o filtro", async () => {
    const user = userEvent.setup();
    const { app } = abrir();
    await lista();
    await user.click(await screen.findByRole("button", { name: /^Anotação de / }));
    await user.click(within(await detalhe()).getByRole("button", { name: /^Ocorrências de / }));
    await waitFor(() => expect((app.router.state.location.search as { pessoa?: string }).pessoa).toBeTruthy());
    const id = (app.router.state.location.search as { pessoa: string }).pessoa;
    expect(await screen.findByText("Pessoa é")).toBeInTheDocument();
    await waitFor(() => {
      const itens = screen.getAllByRole("button", { name: /^[^,]+ de [^,]+, \d\d\/\d\d/ });
      expect(itens.length).toBeGreaterThan(0);
    });
    // Só da pessoa filtrada: os botões de nome na lista são todos dela.
    const nomes = new Set(screen.getAllByRole("button", { name: /^Ocorrências de / }).map((b) => b.getAttribute("aria-label")));
    expect(nomes.size).toBe(1);
    // O nome na lista também filtra (aqui, a mesma pessoa; vale o atalho).
    await user.click(screen.getByRole("button", { name: "Tirar o filtro Pessoa" }));
    await waitFor(() => expect((app.router.state.location.search as { pessoa?: string }).pessoa).toBeUndefined());
    expect(id).toMatch(/^p-/);
  });

  it("o nome na lista filtra pela pessoa; Ver pessoa abre a janela da pessoa sem sair de Ocorrências", async () => {
    const user = userEvent.setup();
    const { app } = abrir();
    await lista();
    await user.click((await screen.findAllByRole("button", { name: /^Ocorrências de / }))[0]!);
    await waitFor(() => expect((app.router.state.location.search as { pessoa?: string }).pessoa).toBeTruthy());
    await user.click(await screen.findByRole("button", { name: /^Anotação de |^[A-Z][^,]* de [^,]+, \d\d\/\d\d/ }));
    await user.click(within(await detalhe()).getByRole("button", { name: "Ver pessoa" }));
    expect(await screen.findByRole("dialog", { name: "Ficha da pessoa" })).toBeInTheDocument();
    expect(app.router.state.location.pathname).toBe("/ocorrencias");
    expect((app.router.state.location.search as { p?: string }).p).toBeTruthy();
    expect(within(screen.getByRole("dialog", { name: "Ficha da pessoa" })).getByRole("tab", { name: "Ocorrências" })).toBeInTheDocument();
  });

  it("por padrão só Ativos; quem saiu fica a um clique (Todos ou Desligados) e o aviso conta as ocultas", async () => {
    const user = userEvent.setup();
    const { banco, bo, app } = abrir();
    const desligada = banco.pessoas[20]!;
    bo.ocorrencias.push({
      id: "oc-desl", seq: 900, pessoa_id: desligada.id, origem: "manual", anexos: 0, versao: 1, excluida: false,
      dados: { pessoa_id: desligada.id, tipo_id: "to-anotacao", inicio: "2026-12-03", fim: null, observacao: null },
    } as never);
    await lista();
    // Ativos é o padrão: a pessoa desligada não aparece e o aviso diz quantas ficaram de fora.
    expect(await screen.findByText(/fora do filtro Ativos\./)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: new RegExp(`^Anotação de ${desligada.nome},`) })).not.toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "Ativos" })).toHaveAttribute("aria-checked", "true");
    await user.click(screen.getByRole("button", { name: "Ver todas" }));
    expect(await screen.findByRole("button", { name: new RegExp(`^Anotação de ${desligada.nome},`) })).toBeInTheDocument();
    expect((app.router.state.location.search as { quem?: string }).quem).toBe("todos");
    expect(screen.queryByText(/estão fora do filtro|está fora do filtro/)).not.toBeInTheDocument();
    await user.click(screen.getByRole("radio", { name: "Desligados" }));
    expect(await screen.findByRole("button", { name: new RegExp(`^Anotação de ${desligada.nome},`) })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Falta de Alice/ })).not.toBeInTheDocument();
  });

  it("vista Mês: calendário com chips; o chip abre o detalhe; o dia abre a lista; Por pessoa traz a tabela com legenda", async () => {
    const user = userEvent.setup();
    const { app } = abrir();
    await lista();
    await user.click(screen.getByRole("radio", { name: "Mês" }));
    const cal = await screen.findByRole("grid", { name: "Calendário do mês" });
    expect((app.router.state.location.search as { vista?: string }).vista).toBe("mes");
    expect(within(cal).getAllByRole("columnheader").map((h) => h.textContent)).toEqual(["seg", "ter", "qua", "qui", "sex", "sáb", "dom"]);
    // Feriado de exemplo (25/12) marcado no dia.
    expect(within(cal).getByText("Feriado de exemplo")).toBeInTheDocument();
    // Um chip abre o detalhe da ocorrência.
    const chip = (await within(cal).findAllByRole("button", { name: /^[^,]+ de [^,]+, \d\d\/\d\d$/ }))[0]!;
    await user.click(chip);
    expect(await detalhe()).toBeInTheDocument();
    await user.click(within(await detalhe()).getByRole("button", { name: "Fechar" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Detalhe da ocorrência" })).not.toBeInTheDocument());
    // O número do dia abre a lista daquele dia.
    const dia = /\d\d\/\d\d$/.exec(chip.getAttribute("aria-label")!)![0];
    await user.click(within(cal).getByRole("button", { name: `Ocorrências de ${dia}` }));
    expect(await screen.findByRole("dialog", { name: new RegExp(`Ocorrências de .*${dia}`) })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    // Por pessoa: linhas = pessoas, colunas = dias, letra do tipo e legenda.
    await user.click(screen.getByRole("radio", { name: "Por pessoa" }));
    const tabela = await screen.findByRole("table", { name: "Ocorrências por pessoa" });
    expect((app.router.state.location.search as { modo?: string }).modo).toBe("pessoa");
    expect(within(tabela).getAllByRole("columnheader").length).toBe(32);
    expect(within(tabela).getAllByRole("button").length).toBeGreaterThan(0);
    expect(screen.getAllByRole("term").length).toBeGreaterThan(0);
  });

  it("colar afastamento sem \"até\": a prévia mostra \"sem volta\"; com \"até\", o período", async () => {
    const user = userEvent.setup();
    const { banco } = abrir();
    await lista();
    const tipo = banco.tiposOcorrencia.find((t) => t.efeito === "afastamento" && t.ativo)!;
    const nome = banco.pessoas[0]!.nome;
    await user.click(screen.getByRole("button", { name: "Colar linhas" }));
    const dlg = await screen.findByRole("dialog", { name: "Colar linhas" });
    expect(within(dlg).getByText(/"até" vazio é sem data de volta/)).toBeInTheDocument();
    await user.click(within(dlg).getByLabelText("Linhas"));
    await user.paste([`08/12\t${nome}\t${tipo.nome}`, `09/12\t${nome}\t${tipo.nome}\t11/12`].join("\n"));
    await user.click(within(dlg).getByRole("button", { name: "Ver prévia de 2 linhas" }));
    const tabela = await within(dlg).findByRole("table", { name: "Prévia das linhas coladas" });
    await waitFor(() => expect(tabela).not.toHaveAttribute("aria-busy"));
    const [aberta, fechada] = within(tabela).getAllByRole("row").slice(1);
    expect(aberta).toHaveTextContent("sem volta");
    expect(fechada).not.toHaveTextContent("sem volta");
    expect(fechada).toHaveTextContent(/a 11\/12/);
  });

  it("colar 5 linhas com 1 nome desconhecido: sugestão, gravar tudo e desfazer pelo lote", async () => {
    const user = userEvent.setup();
    const { banco, bo } = abrir();
    await lista();
    const [a, b, c, d] = banco.pessoas.map((p) => p.nome);
    const texto = [
      "Data\tPessoa\tTipo\tAté",
      `08/12\t${a}\tF`,
      `09/12\t${b!.slice(0, -2)}\tAnotação`,
      `10/12\t${c}\tA\t11/12`,
      `12/12\t${d}\tN`,
      `14/12\t${a}\tFalta`,
    ].join("\n");
    await user.click(screen.getByRole("button", { name: "Colar linhas" }));
    const dlg = await screen.findByRole("dialog", { name: "Colar linhas" });
    await user.click(within(dlg).getByLabelText("Linhas"));
    await user.paste(texto);
    await user.click(within(dlg).getByRole("button", { name: "Ver prévia de 5 linhas" }));
    const tabela = await within(dlg).findByRole("table", { name: "Prévia das linhas coladas" });
    await waitFor(() => expect(tabela).not.toHaveAttribute("aria-busy"));
    expect(await within(dlg).findByText(/1 linha precisa de correção/)).toBeInTheDocument();
    expect(within(tabela).getByText("pessoa não encontrada")).toBeInTheDocument();
    expect(within(dlg).getByRole("button", { name: "Gravar 5 linhas" })).toBeDisabled();

    await user.click(within(tabela).getByRole("button", { name: b! }));
    await within(dlg).findByText("Tudo certo. Ou grava tudo, ou nada.");
    const antes = bo.ocorrencias.filter((o) => !o.excluida).length;
    await user.click(within(dlg).getByRole("button", { name: "Gravar 5 linhas" }));
    await screen.findByText("5 ocorrências lançadas.");
    expect(screen.queryByRole("dialog", { name: "Colar linhas" })).not.toBeInTheDocument();
    expect(bo.ocorrencias.filter((o) => !o.excluida).length).toBe(antes + 5);
    await user.click(screen.getByRole("button", { name: "Desfazer" }));
    await screen.findByText("Colagem desfeita.");
    expect(bo.ocorrencias.filter((o) => !o.excluida).length).toBe(antes);
  });

  it("popup: anexa um arquivo ao lançar", async () => {
    const user = userEvent.setup();
    const { bo, banco } = abrir();
    await lista();
    const dlg = await novo(user);
    await escolherPessoa(user, dlg, banco.pessoas[0]!.nome);
    await escolherTipo(user, dlg, "Atestado");
    const pdf = new File(["%PDF-1.4 ficticio"], "atestado-ficticio.pdf", { type: "application/pdf" });
    await user.upload(within(dlg).getByTestId("entrada-arquivo"), pdf);
    expect(within(dlg).getByText("atestado-ficticio.pdf")).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: "Lançar" }));
    await screen.findByText("Ocorrência lançada.");
    await waitFor(() => expect(bo.ocorrencias.some((o) => o.anexos === 1)).toBe(true));
  });

  it("ocorrência importada: selo com a linha do arquivo", async () => {
    const user = userEvent.setup();
    const { bo } = abrir();
    const atestado = bo.ocorrencias.find((o) => !o.excluida && o.anexos === 0 && o.dados.tipo_id === "to-atestado") ?? bo.ocorrencias[0]!;
    atestado.importacao = { importacao_id: "imp-1", linha: 7 };
    await lista();
    // O atestado pode estar em "Em andamento": abre o grupo se houver.
    const grupo = screen.queryByRole("button", { name: /\d+ em andamento/ });
    if (grupo) await user.click(grupo);
    const selo = await screen.findByText("importado, sem anexo");
    await user.hover(selo);
    expect(await screen.findByRole("tooltip")).toHaveTextContent("Importado, linha 7");
  });

  it("a Consulta vê a lista sem \"Nova ocorrência\" e sem Atestados do mês", async () => {
    abrir("/ocorrencias", "consulta");
    await lista();
    expect(screen.queryByRole("button", { name: "Nova ocorrência" })).not.toBeInTheDocument();
    // Sem documentos de saúde para a Consulta: nem a visão "Atestados do mês" (o filtro voltaria 403).
    expect(screen.queryByRole("radio", { name: "Atestados do mês" })).not.toBeInTheDocument();
  });

  it("Atestados do mês: conta os que cruzam a competência e os sem anexo", async () => {
    const user = userEvent.setup();
    abrir("/ocorrencias?visao=atestados");
    await lista();
    await screen.findByText(/1 sem anexo/);
    const grupo = screen.queryByRole("button", { name: /\d+ em andamento/ });
    if (grupo) await user.click(grupo);
    expect(screen.getAllByRole("button", { name: /^Atestado de / }).length).toBe(2);
    expect(screen.getByText("Documento de saúde: o acesso fica registrado.")).toBeInTheDocument();
  });
});


describe("Configurações › Ocorrências", () => {
  const janela = () => screen.findByRole("dialog", { name: /Configurações/ });

  it("tipos: o efeito trava depois do primeiro uso; tipo novo com atalho", async () => {
    const user = userEvent.setup();
    abrir("/ocorrencias?config=tipos-ocorrencia", "direcao");
    const j = await janela();
    await user.click(await within(j).findByRole("button", { name: "Editar Falta" }));
    const falta = await screen.findByRole("dialog", { name: "Falta" });
    expect(within(falta).getByText(/Travado: já usado em/)).toBeInTheDocument();
    expect(within(falta).queryByRole("button", { name: /Efeito no fechamento/ })).not.toBeInTheDocument();
    await user.click(within(falta).getByRole("button", { name: "Fechar" }));

    await user.click(within(j).getByRole("button", { name: "Novo tipo" }));
    const novo = await screen.findByRole("dialog", { name: "Novo tipo de ocorrência" });
    await user.type(within(novo).getByLabelText("Nome"), "Troca combinada");
    await user.type(within(novo).getByLabelText("Atalho (opcional)"), "tc");
    // Sem uso, o efeito se escolhe.
    expect(within(novo).getByRole("button", { name: /Efeito no fechamento/ })).toBeInTheDocument();
    await user.click(within(novo).getByRole("button", { name: "Criar" }));
    await screen.findByText("Tipo criado.");
    expect(await within(j).findByRole("button", { name: "Editar Troca combinada" })).toHaveTextContent("TC");
  });

  it("fornecedores: cria a empresa do extra terceirizado", async () => {
    const user = userEvent.setup();
    abrir("/ocorrencias?config=fornecedores", "administrativo");
    const j = await janela();
    expect(await within(j).findByRole("button", { name: "Editar Cuidados Fictícios Ltda." })).toBeInTheDocument();
    await user.click(within(j).getByRole("button", { name: "Novo fornecedor" }));
    const novo = await screen.findByRole("dialog", { name: "Novo fornecedor" });
    await user.type(within(novo).getByLabelText("Nome"), "Apoio Fictício Ltda.");
    await user.click(within(novo).getByRole("button", { name: "Criar" }));
    await screen.findByText("Fornecedor criado.");
    expect(await within(j).findByRole("button", { name: "Editar Apoio Fictício Ltda." })).toBeInTheDocument();
  });

  it("valores: a Direção grava um valor novo a partir de uma data, com a prévia de impacto; o histórico mostra os dois", async () => {
    const user = userEvent.setup();
    abrir("/ocorrencias?config=valores", "direcao");
    const j = await janela();
    const linha = (await within(j).findByText("Externo na emergência")).closest("li")!;
    await user.click(within(linha).getByRole("button", { name: "Novo valor" }));
    const dlg = await screen.findByRole("dialog", { name: "Externo na emergência" });
    expect(await within(dlg).findByRole("status")).toHaveTextContent(/^\d+ vínculos afetados\.$/);
    await user.type(within(dlg).getByLabelText("Valor"), "160");
    const data = within(dlg).getByLabelText("A partir de");
    await user.clear(data);
    await user.type(data, "15/12/2026");
    await user.type(within(dlg).getByLabelText("Motivo (opcional)"), "Reajuste fictício");
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    await screen.findByText(/^Externo na emergência: R\$\s160,00 a partir de 15\/12\/2026\.$/);
    await user.click(within(linha).getByRole("button", { name: "Histórico" }));
    const hist = within(linha).getByRole("list", { name: "Histórico de Externo na emergência" });
    expect(within(hist).getAllByRole("listitem")).toHaveLength(3);
    expect(within(hist).getAllByRole("listitem")[0]).toHaveTextContent("Reajuste fictício");
  });

  it("valores: a regra do extra no contracheque (D36) em grupo próprio; divisor e horas são números", async () => {
    const user = userEvent.setup();
    abrir("/ocorrencias?config=valores", "direcao");
    const j = await janela();
    const grupo = await within(j).findByRole("list", { name: "Extra em holerite" });
    expect(grupo).toHaveTextContent("60,67%");
    expect(within(j).queryByText("Interno no contracheque")).not.toBeInTheDocument(); // aposentado pela D36
    const divisor = within(grupo).getByText("Divisor do salário-hora").closest("li")!;
    expect(divisor).toHaveTextContent("220 desde");
    await user.click(within(divisor).getByRole("button", { name: "Novo valor" }));
    const dlg = await screen.findByRole("dialog", { name: "Divisor do salário-hora" });
    await user.type(within(dlg).getByLabelText("Número"), "21,5");
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    expect(await within(dlg).findByText("Informe um número inteiro.")).toBeInTheDocument();
    await user.clear(within(dlg).getByLabelText("Número"));
    await user.type(within(dlg).getByLabelText("Número"), "210");
    const data = within(dlg).getByLabelText("A partir de");
    await user.clear(data);
    await user.type(data, "01/01/2027");
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    await screen.findByText("Divisor do salário-hora: 210 a partir de 01/01/2027.");
  });

  it("valores: quem não administra só lê", async () => {
    abrir("/ocorrencias?config=valores", "administrativo");
    const j = await janela();
    await within(j).findByText("Externo na emergência");
    expect(within(j).getByRole("list", { name: "Extras" })).toBeInTheDocument();
    expect(within(j).queryByRole("button", { name: "Novo valor" })).not.toBeInTheDocument();
  });
});

describe("Perfil › Ocorrências e celular", () => {
  it("o perfil mostra a grade só da pessoa, com a linha de entrada já preenchida", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("/pessoas/p-02?aba=ocorrencias");
    const g = await grade("Ocorrências de Bruno Exemplo em dez/2026");
    expect(within(g).queryByText(/^Alice/)).not.toBeInTheDocument();
    expect(within(entrada()).getByRole("combobox", { name: "Pessoa" })).toHaveValue("Bruno Exemplo");
    await user.click(within(entrada()).getByLabelText("Data"));
    await user.keyboard("10");
    await user.click(within(entrada()).getByRole("combobox", { name: "Tipo" }));
    await user.keyboard("f{Enter}");
    await user.keyboard("{Control>}{Enter}{/Control}");
    await screen.findByText("Ocorrência lançada.");
    expect(corpos.at(-1)?.corpo).toEqual(expect.objectContaining({ pessoa_id: "p-02", inicio: "2026-12-10" }));
    // Mês anterior pelo seletor de competência.
    await user.click(screen.getByRole("button", { name: "Mês anterior" }));
    await grade("Ocorrências de Bruno Exemplo em nov/2026");
  });

  describe("no celular", () => {
    beforeEach(() => {
      vi.stubGlobal("matchMedia", (q: string) => ({ matches: q.includes("max-width"), media: q, addEventListener() {}, removeEventListener() {} }));
    });
    afterEach(() => vi.unstubAllGlobals());

    it("o toque no cartão abre o detalhe numa folha, com o avatar da pessoa", async () => {
      const user = userEvent.setup();
      abrir();
      const lista = await screen.findByRole("list", { name: "Ocorrências de dez/2026" });
      await waitFor(() => expect(within(lista).getAllByRole("listitem").length).toBeGreaterThan(3));
      await user.click(within(lista).getAllByRole("button", { name: /, \d\d\/\d\d$/ })[0]!);
      const det = await detalhe();
      expect(within(det).getByRole("button", { name: "Ver pessoa" })).toBeInTheDocument();
      expect(within(det).getByText("Período")).toBeInTheDocument();
    });

    it("vista Mês no celular: mini-calendário com pontos e a lista do dia escolhido", async () => {
      const user = userEvent.setup();
      abrir("/ocorrencias?vista=mes");
      const mini = await screen.findByRole("group", { name: /^Calendário de dez\/2026/ });
      expect(screen.queryByRole("radio", { name: "Por pessoa" })).not.toBeInTheDocument();
      const comOcorrencia = (await within(mini).findAllByRole("button", { name: /ocorrência/ }))[0]!;
      await user.click(comOcorrencia);
      expect(comOcorrencia).toHaveAttribute("aria-pressed", "true");
      const itens = await screen.findByRole("list", { name: /^Ocorrências de \d\d\/\d\d$/ });
      await user.click(within(itens).getAllByRole("button")[0]!);
      expect(await detalhe()).toBeInTheDocument();
    });

    it("cada cartão leva o avatar com as iniciais e o filtro padrão é Ativos", async () => {
      abrir();
      const lista = await screen.findByRole("list", { name: "Ocorrências de dez/2026" });
      await waitFor(() => expect(within(lista).getAllByRole("listitem").length).toBeGreaterThan(3));
      for (const li of within(lista).getAllByRole("listitem")) expect(li.querySelector("[class*=rounded-full]")?.textContent).toMatch(/^[A-ZÀ-Ý]{1,2}$/);
      expect(screen.getByRole("radio", { name: "Ativos" })).toHaveAttribute("aria-checked", "true");
    });

    it("lista em cartões, sem a grade, e o lançamento simples", async () => {
      const user = userEvent.setup();
      const { corpos } = abrir();
      const lista = await screen.findByRole("list", { name: "Ocorrências de dez/2026" });
      await waitFor(() => expect(within(lista).getAllByRole("listitem").length).toBeGreaterThan(3));
      expect(screen.queryByRole("grid")).not.toBeInTheDocument();

      await user.click(screen.getByRole("button", { name: "Lançar ocorrência" }));
      const dlg = await screen.findByRole("dialog", { name: "Lançar ocorrência" });
      await user.type(within(dlg).getByRole("combobox", { name: "Pessoa" }), "bruno");
      await user.click(await screen.findByRole("option", { name: /^Bruno Exemplo/ }));
      await user.click(within(dlg).getByRole("button", { name: /^Tipo/ }));
      await user.click(await screen.findByRole("option", { name: /^Falta$/ }));
      await within(dlg).findByText(/plant|dia/);
      await user.click(within(dlg).getByRole("button", { name: "Lançar" }));
      await screen.findByText("Ocorrência lançada.");
      expect(corpos.at(-1)?.corpo).toEqual(expect.objectContaining({ pessoa_id: "p-02", tipo_id: "to-falta", inicio: HOJE }));
    });
  });
});


describe("exportar ocorrências", () => {
  it("baixa o mês com os filtros da tela e avisa; a Consulta não vê o botão", async () => {
    const user = userEvent.setup();
    const pedidos: string[] = [];
    const salvos: string[] = [];
    URL.createObjectURL = () => "blob:falso";
    URL.revokeObjectURL = () => {};
    vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(function (this: HTMLAnchorElement) {
      salvos.push(this.download);
    });
    abrir("/ocorrencias?competencia=2026-11&origem=%5B%22manual%22%5D");
    const real = globalThis.fetch;
    globalThis.fetch = (async (req: Request) => {
      if (req.url.includes("/ocorrencias/exportar")) {
        pedidos.push(new URL(req.url).search);
        return new Response("a;b", { status: 200, headers: { "Content-Disposition": 'attachment; filename="ocorrencias-2026-11.csv"' } });
      }
      return real(req);
    }) as typeof fetch;
    await user.click(await screen.findByRole("button", { name: "Exportar CSV" }));
    await waitFor(() => expect(salvos).toEqual(["ocorrencias-2026-11.csv"]));
    expect(pedidos[0]).toContain("competencia=2026-11");
    expect(pedidos[0]).toContain("origem=manual");
    expect(pedidos[0]).toContain("formato=csv");
    expect(pedidos[0]).toContain("quem=equipe_atual");
    expect(await screen.findByText(/Arquivo gerado: ocorrencias-2026-11.csv/)).toBeInTheDocument();
  });

  it("a Consulta não vê o botão de exportar", async () => {
    abrir("/ocorrencias", "consulta");
    await screen.findByRole("heading", { name: "Ocorrências" });
    expect(screen.queryByRole("button", { name: "Exportar CSV" })).not.toBeInTheDocument();
  });
});
