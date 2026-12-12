// Ocorrências (F2, fatia 1): grade com a linha de entrada no fim, teclado (Tab/Enter, Ctrl+Enter, ↑/↓, Esc), prévia de
// impacto, extras (D31) e desfazer. Só dados fictícios; nunca valores de VA/VT/folha.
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
        extra: { modalidade: "externo_emergencia", valor_centavos: 18000, valor_motivo: "Chamado de madrugada", pagamento: "a_pagar", pago_em: null },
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
    await user.click(within(entrada()).getByRole("button", { name: /Lançar/ }));
    await screen.findByText("Ocorrência lançada.");
    expect(corpos.at(-1)!.corpo).toEqual(
      expect.objectContaining({ inicio: "2025-12-10", extra: { modalidade: "interno_por_fora", valor_centavos: 12000, pagamento: "a_pagar", pago_em: null } }),
    );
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
