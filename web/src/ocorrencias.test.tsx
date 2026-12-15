// Ocorrências (F2, fatia 1): grade com a linha de entrada no fim, teclado (Tab/Enter, Ctrl+Enter, ↑/↓, Esc), prévia de
// impacto, extras (D31) e desfazer. Só dados fictícios; nunca valores de VA/VT/folha.
import { createMemoryHistory } from "@tanstack/react-router";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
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

const grade = async (nome: RegExp | string = /^Ocorrências de/) => {
  const g = await screen.findByRole("grid", { name: nome });
  await waitFor(() => expect(g).not.toHaveAttribute("aria-busy"));
  return g;
};
const entrada = () => screen.getByRole("row", { name: "Nova ocorrência" });

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => vi.useRealTimers());

describe("grade de ocorrências", () => {
  it("abre com o foco na data da linha de entrada e lista o mês com impacto, sem valores de benefício", async () => {
    abrir();
    const g = await grade("Ocorrências de dez/2026");
    await waitFor(() => expect(within(entrada()).getByLabelText("Data")).toHaveFocus());
    expect(within(g).getAllByRole("row").length).toBeGreaterThan(5);
    // Atestado que começou em novembro aparece em dezembro, com a divisão por competência.
    expect(within(g).getByText(/^nov: \d+ · dez: \d+$/)).toBeInTheDocument();
    expect(within(g).queryByText(/VA|VT/)).not.toBeInTheDocument();
  });

  it("lança atestado de 3 plantões cruzando o mês só com teclado; a data fica na linha seguinte", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("/ocorrencias?competencia=2026-11");
    await grade("Ocorrências de nov/2026");
    await waitFor(() => expect(within(entrada()).getByLabelText("Data")).toHaveFocus());
    await user.keyboard("24{Enter}");
    await waitFor(() => expect(within(entrada()).getByRole("combobox", { name: "Pessoa" })).toHaveFocus());
    await user.keyboard("bruno");
    await screen.findByRole("option", { name: "Bruno Exemplo" });
    await user.keyboard("{Enter}");
    expect(within(entrada()).getByRole("combobox", { name: "Tipo" })).toHaveFocus();
    // Atalho "A" (há também ADV): a lista põe Atestado primeiro, o Enter escolhe e vai para "Até".
    await user.keyboard("a");
    expect((await screen.findAllByRole("option"))[0]).toHaveTextContent("Atestado");
    await user.keyboard("{Enter}");
    await waitFor(() => expect(within(entrada()).getByLabelText("Até")).toHaveFocus());
    await user.keyboard("03/12");
    const linha = entrada();
    await within(linha).findByText(/^\d plantões: .*\/11, .*\/12$/);
    expect(within(linha).getByText(/^nov: \d · dez: \d$/)).toBeInTheDocument();
    await user.keyboard("{Control>}{Enter}{/Control}");

    await screen.findByText("Ocorrência lançada.");
    expect(corpos.at(-1)).toEqual({
      rota: "POST /api/v1/ocorrencias",
      corpo: expect.objectContaining({ pessoa_id: "p-02", tipo_id: "to-atestado", inicio: "2026-11-24", fim: "2026-12-03", extra: null }),
    });
    const g = await grade("Ocorrências de nov/2026");
    await within(g).findByText("Gravada");
    // A próxima linha já vem com 24/11 e o foco na pessoa.
    await waitFor(() => expect(within(entrada()).getByLabelText("Data")).toHaveValue("24/11"));
    await waitFor(() => expect(within(entrada()).getByRole("combobox", { name: "Pessoa" })).toHaveFocus());
  });

  it("extra externo de emergência com pessoa nova inline: valor padrão do parâmetro e motivo quando muda", async () => {
    const user = userEvent.setup();
    const { corpos, bo } = abrir();
    await grade();
    await waitFor(() => expect(within(entrada()).getByLabelText("Data")).toHaveFocus());
    await user.keyboard("6{Enter}Zélia Nova Externa");
    await user.click(await screen.findByRole("option", { name: "Nova pessoa externa: Zélia Nova Externa" }));
    // Virou extra, na modalidade de emergência, com o padrão R$ 150,00.
    const linha = entrada();
    expect(within(linha).getByRole("combobox", { name: "Tipo" })).toHaveValue("Extra");
    const extra = screen.getByRole("group", { name: "Dados do extra" });
    expect(within(extra).getByRole("radio", { name: "Emergência" })).toHaveAttribute("aria-checked", "true");
    expect(within(extra).getByLabelText("Valor (PIX)")).toHaveValue(formatarReais(15000));
    const externo = screen.getByRole("group", { name: "Nova pessoa externa" });
    await user.type(within(externo).getByLabelText("Telefone"), "00 0000-0000");
    await user.type(within(externo).getByLabelText("Chave PIX"), "chave-ficticia-zelia");

    await user.clear(within(extra).getByLabelText("Valor (PIX)"));
    await user.type(within(extra).getByLabelText("Valor (PIX)"), "180");
    await user.click(within(linha).getByRole("button", { name: /Lançar/ }));
    expect(await screen.findByText(/O valor é diferente do padrão: informe o motivo\./)).toBeInTheDocument();
    await user.type(within(extra).getByLabelText("Motivo do valor diferente"), "Chamado de madrugada");
    await user.click(within(linha).getByRole("button", { name: /Lançar/ }));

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

  it("extra antes da vigência do padrão: pede o valor e não pede motivo", async () => {
    const user = userEvent.setup();
    const { corpos, banco } = abrir("/ocorrencias?competencia=2025-12");
    await grade("Ocorrências de dez/2025");
    const nome = banco.pessoas[2]!.nome;
    await waitFor(() => expect(within(entrada()).getByLabelText("Data")).toHaveFocus());
    await user.keyboard(`10{Enter}${nome.split(" ")[0]}`);
    await user.click(await screen.findByRole("option", { name: nome }));
    await user.click(within(entrada()).getByRole("combobox", { name: "Tipo" }));
    // "E" é o único atalho com E: escolhe de uma vez.
    await user.keyboard("e");
    const extra = await screen.findByRole("group", { name: "Dados do extra" });
    expect(within(extra).getByLabelText("Valor (PIX)")).toHaveValue("");
    expect(within(extra).getByText(/Sem valor padrão nesta data/)).toBeInTheDocument();
    await user.click(within(entrada()).getByRole("button", { name: /Lançar/ }));
    expect(await screen.findByText(/Não há valor padrão nesta data: informe o valor\./)).toBeInTheDocument();
    await user.type(within(extra).getByLabelText("Valor (PIX)"), "120");
    expect(within(extra).queryByLabelText("Motivo do valor diferente")).not.toBeInTheDocument();
    expect(within(extra).getByRole("radio", { name: "Dia" })).toHaveAttribute("aria-checked", "true");
    await user.click(within(extra).getByRole("radio", { name: "Noite" }));
    await user.click(within(entrada()).getByRole("button", { name: /Lançar/ }));
    await screen.findByText("Ocorrência lançada.");
    expect(corpos.at(-1)!.corpo).toEqual(
      expect.objectContaining({ inicio: "2025-12-10", extra: { modalidade: "interno_por_fora", turno: "N", valor_centavos: 12000, pagamento: "a_pagar", pago_em: null } }),
    );

    // Na alteração, o turno lido volta junto (omitir apagaria).
    await user.click(within(entrada()).getByLabelText("Data"));
    await user.keyboard("{ArrowUp}{Enter}");
    const editando = await screen.findByRole("row", { name: /^Editando / });
    const painel = await screen.findByRole("group", { name: "Dados do extra" });
    expect(within(painel).getByRole("radio", { name: "Noite" })).toHaveAttribute("aria-checked", "true");
    await user.clear(within(painel).getByLabelText("Valor (PIX)"));
    await user.type(within(painel).getByLabelText("Valor (PIX)"), "130");
    await user.click(within(editando).getByRole("button", { name: /Salvar/ }));
    await waitFor(() => expect((corpos.at(-1)!.corpo as { extra?: unknown }).extra).toMatchObject({ turno: "N", valor_centavos: 13000 }));
  });

  it("duplicata provável avisa (mesmo sem esperar a prévia) e só lança com \"Lançar mesmo assim\"", async () => {
    const user = userEvent.setup();
    const { corpos, banco } = abrir();
    await grade();
    const nome = banco.pessoas[1]!.nome;
    await waitFor(() => expect(within(entrada()).getByLabelText("Data")).toHaveFocus());
    await user.keyboard(`3{Enter}${nome.split(" ")[0]}`);
    await user.click(await screen.findByRole("option", { name: nome }));
    await user.click(within(entrada()).getByRole("combobox", { name: "Tipo" }));
    // "f" não decide sozinho (há FP e FT): a lista põe Falta (atalho F) primeiro e o Enter escolhe.
    await user.keyboard("f");
    expect((await screen.findAllByRole("option"))[0]).toHaveTextContent(/^FaltaF$/);
    await user.keyboard("{Enter}");
    // Ctrl+Enter sem esperar a prévia: a checagem de duplicata não pode usar a prévia de outra linha.
    await user.keyboard("{Control>}{Enter}{/Control}");
    expect(await screen.findByText(`Já existe Falta de ${nome} em 03/12.`)).toBeInTheDocument();
    expect(corpos).toHaveLength(0);
    await user.click(screen.getByRole("button", { name: "Lançar mesmo assim" }));
    await screen.findByText("Ocorrência lançada.");
    expect(corpos).toHaveLength(1);
  });

  it("Esc limpa a linha de entrada; ↑ vai para a linha de cima; Enter edita; Esc cancela a edição", async () => {
    const user = userEvent.setup();
    abrir();
    const g = await grade();
    await waitFor(() => expect(within(entrada()).getByLabelText("Data")).toHaveFocus());
    await user.keyboard("5{Enter}bru{Escape}{Escape}");
    expect(within(entrada()).getByRole("combobox", { name: "Pessoa" })).toHaveValue("");
    expect(within(entrada()).getByLabelText("Data")).toHaveValue("05/12");
    await user.keyboard("{ArrowUp}");
    const celula = document.activeElement as HTMLElement;
    expect(celula).toHaveAttribute("role", "gridcell");
    await user.keyboard("{Enter}");
    const editando = await within(g).findByRole("row", { name: /^Editando / });
    await waitFor(() => expect(within(editando).getByLabelText("Data")).toHaveFocus());
    await user.keyboard("{Escape}");
    await waitFor(() => expect(within(g).queryByRole("row", { name: /^Editando / })).not.toBeInTheDocument());
  });

  it("Delete exclui a linha, com Desfazer", async () => {
    const user = userEvent.setup();
    abrir();
    const g = await grade();
    const anotacao = within(g).getByText("Anotação").closest("tr")!;
    await user.click(within(anotacao).getAllByRole("gridcell")[0]!);
    await user.keyboard("{Delete}");
    await screen.findByText(/^Anotação de .* excluída\.$/);
    await waitFor(() => expect(within(g).queryByText("Anotação")).not.toBeInTheDocument());
    await user.click(screen.getByRole("button", { name: "Desfazer" }));
    await screen.findByText("Exclusão desfeita.");
    expect(await within(g).findByText("Anotação")).toBeInTheDocument();
  });

  it("colar afastamento sem \"até\": a prévia mostra \"sem volta\"; com \"até\", o período", async () => {
    const user = userEvent.setup();
    const { banco } = abrir();
    await grade();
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
    await grade();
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

  it("anexo por linha: o 📎 envia o arquivo e liga à ocorrência; arrastar para a linha também", async () => {
    const user = userEvent.setup();
    const { bo } = abrir();
    const g = await grade();
    const linha = within(g).getAllByText("sem anexo")[0]!.closest("tr")!;
    const id = linha.dataset.id!;
    const pdf = new File(["%PDF-1.4 ficticio"], "atestado-ficticio.pdf", { type: "application/pdf" });
    await user.upload(within(linha).getByTestId("entrada-arquivo"), pdf);
    await screen.findByText(/^Anexo ligado a Atestado de .*: atestado-ficticio\.pdf\.$/);
    expect(bo.ocorrencias.find((o) => o.id === id)!.anexos).toBe(1);
    await waitFor(() => expect(within(g).getByRole("row", { name: (_n, el) => el.getAttribute("data-id") === id })).not.toHaveTextContent("sem anexo"));

    // Arrastar um arquivo para a linha da anotação.
    const anotacao = within(g).getByText("Anotação").closest("tr")!;
    const outro = new File(["%PDF-1.4"], "anotacao.pdf", { type: "application/pdf" });
    fireEvent.drop(anotacao, { dataTransfer: { files: [outro], types: ["Files"] } });
    await screen.findByText(/^Anexo ligado a Anotação de .*: anotacao\.pdf\.$/);
  });

  it("ocorrência importada do Sentinela: selo “legado” com o que a planilha dizia", async () => {
    const user = userEvent.setup();
    const { bo } = abrir();
    const atestado =bo.ocorrencias.find((o) => !o.excluida && o.anexos === 0 && o.dados.tipo_id === "to-atestado") ?? bo.ocorrencias[0]!;
    atestado.legado = { importacao_id: "imp-1", aba: "Eventos - Interno", linha: 7, tipo_legado: "Atestado Plantão", equipe: null, pago: null };
    const g = await grade();
    const selo = await within(g).findByText("legado, sem anexo");
    await user.hover(selo);
    expect(await screen.findByRole("tooltip")).toHaveTextContent("Importado do Sentinela: Eventos - Interno, linha 7, “Atestado Plantão”.");
  });

  it("a Consulta vê a grade sem a linha de entrada e sem Atestados do mês", async () => {
    abrir("/ocorrencias", "consulta");
    await grade();
    expect(screen.queryByRole("row", { name: "Nova ocorrência" })).not.toBeInTheDocument();
    // Sem documentos de saúde para a Consulta: nem a visão "Atestados do mês" (o filtro voltaria 403).
    expect(screen.queryByRole("radio", { name: "Atestados do mês" })).not.toBeInTheDocument();
  });

  it("Atestados do mês: conta os que cruzam a competência e os sem anexo", async () => {
    abrir("/ocorrencias?visao=atestados");
    const g = await grade("Atestados de dez/2026");
    expect(within(g).getAllByText("Atestado").length).toBe(2);
    expect(screen.getByText(/1 sem anexo/)).toBeInTheDocument();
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

