// Ficha completa (F1, fatia 1b): listas com busca, sim/não e áreas tipados, sensíveis só pelo revelar, contatos,
// dependentes, campos do vínculo, experiência, benefícios, férias e afastamentos, documentos em dois passos.
// Só dados fictícios; telefones montados na execução.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { type Banco, criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-07";
type Papel = "direcao" | "administrativo" | "consulta";

function abrir(caminho: string, papel: Papel = "administrativo") {
  const banco: Banco = criarBanco(HOJE);
  const pedidos: Array<{ chave: string; corpo: unknown; idempotencia: string | null }> = [];
  const rotas = rotasPessoas(banco, { papel });
  const comCorpo = Object.fromEntries(
    Object.entries(rotas).map(([chave, f]) => [
      chave,
      async (req: Request, params: Record<string, string>) => {
        if (req.method !== "GET")
          pedidos.push({
            chave: `${req.method} ${new URL(req.url).pathname}`,
            corpo: await req.clone().json().catch(() => null),
            idempotencia: req.headers.get("Idempotency-Key"),
          });
        return f(req, params);
      },
    ]),
  );
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario(papel), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...comCorpo,
  });
  render(<App app={criarApp(createMemoryHistory({ initialEntries: [caminho] }))} />);
  const ultimo = (prefixo: string) => [...pedidos].reverse().find((p) => p.chave.startsWith(prefixo));
  return { banco, pedidos, ultimo };
}

const pessoa = (b: Banco, id: string) => b.pessoas.find((p) => p.id === id)!;

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => vi.useRealTimers());

describe("dados pessoais", () => {
  it("UF pelo seletor próprio com busca: grava o código", async () => {
    const user = userEvent.setup();
    const { ultimo } = abrir("/pessoas/p-01?aba=pessoais");
    await user.click(await screen.findByRole("button", { name: "UF de nascimento: SP · São Paulo" }));
    await user.type(screen.getByRole("combobox", { name: "Buscar em UF de nascimento" }), "bahia");
    await user.click(screen.getByRole("option", { name: /BA · Bahia/ }));
    await waitFor(() => expect(ultimo("PATCH")?.corpo).toEqual({ campo: "nascimento_uf", valor: "BA", versao: 1 }));
    expect(await screen.findByRole("button", { name: "UF de nascimento: BA · Bahia" })).toBeInTheDocument();
  });

  it("nacionalidade vem do país de nascimento (automático); outro país só quando difere", async () => {
    const user = userEvent.setup();
    const { ultimo } = abrir("/pessoas/p-01?aba=pessoais");
    const bloco = (await screen.findByRole("heading", { name: "Naturalidade e documentos" })).closest("section")!;
    await user.click(within(bloco).getByRole("button", { name: "Nacionalidade: Brasil · automático" }));
    await user.type(screen.getByRole("combobox", { name: "Buscar em Nacionalidade" }), "portugal");
    await user.click(screen.getByRole("option", { name: "Portugal" }));
    await waitFor(() => expect(ultimo("PATCH")?.corpo).toEqual({ campo: "nacionalidade", valor: "Portugal", versao: 1 }));
    await user.click(await screen.findByRole("button", { name: "Nacionalidade: Portugal" }));
    await user.click(screen.getByRole("option", { name: "Brasil · automático" }));
    await waitFor(() => expect(ultimo("PATCH")?.corpo).toMatchObject({ campo: "nacionalidade", valor: null }));
  });

  it("cidade de nascimento: o texto antigo fica a revisar; a busca do servidor grava o código do IBGE", async () => {
    const user = userEvent.setup();
    const { ultimo } = abrir("/pessoas/p-01?aba=pessoais");
    await user.click(await screen.findByRole("button", { name: "Cidade de nascimento: Cidade Exemplo · a revisar" }));
    await user.type(screen.getByRole("combobox", { name: "Buscar em Cidade de nascimento" }), "sant");
    await user.click(await screen.findByRole("option", { name: "Santos" }));
    await waitFor(() => expect(ultimo("PATCH")?.corpo).toEqual({ campo: "nascimento_municipio_ibge", valor: "3548500", versao: 1 }));
    expect(await screen.findByRole("button", { name: "Cidade de nascimento: Santos" })).toBeInTheDocument();
  });

  it("CEP preenche o endereço; trocar o que já está preenchido pede confirmação; depois, o Número", async () => {
    const user = userEvent.setup();
    const { pedidos } = abrir("/pessoas/p-01?aba=pessoais");
    await user.click(await screen.findByRole("button", { name: /^CEP: .*Editar$/ }));
    const campo = screen.getByRole("textbox", { name: "CEP" });
    await user.clear(campo);
    await user.type(campo, "12345678{Enter}");
    const dlg = await screen.findByRole("dialog", { name: "Trocar pelo endereço do CEP?" }, { timeout: 4000 });
    expect(within(dlg).getByText("Rua Fictícia")).toBeInTheDocument();
    expect(within(dlg).getByText("Santos")).toBeInTheDocument();
    expect(within(dlg).queryByText(/Bairro:/)).not.toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: "Trocar" }));
    expect(await screen.findByText("Endereço trocado pelo do CEP.")).toBeInTheDocument();
    const patches = pedidos.filter((x) => x.chave.startsWith("PATCH")).map((x) => (x.corpo as { campo: string; valor: unknown }));
    expect(patches.map((x) => [x.campo, x.valor])).toEqual([
      ["cep", "12345678"],
      ["logradouro", "Rua Fictícia"],
      ["cidade", "Santos"],
    ]);
    expect(await screen.findByRole("textbox", { name: "Número" })).toHaveFocus();
  });

  it("CEP não encontrado: aviso discreto, nada mais muda", async () => {
    const user = userEvent.setup();
    const { pedidos } = abrir("/pessoas/p-01?aba=pessoais");
    await user.click(await screen.findByRole("button", { name: /^CEP: .*Editar$/ }));
    const campo = screen.getByRole("textbox", { name: "CEP" });
    await user.clear(campo);
    await user.type(campo, "99999999{Enter}");
    expect(await screen.findByText("CEP não encontrado.", {}, { timeout: 4000 })).toBeInTheDocument();
    expect(pedidos.filter((x) => x.chave.startsWith("PATCH")).map((x) => (x.corpo as { campo: string }).campo)).toEqual(["cep"]);
  });

  it("áreas de formação vão como lista", async () => {
    const user = userEvent.setup();
    const { banco, ultimo } = abrir("/pessoas/p-01?aba=pessoais");
    await user.click(await screen.findByRole("button", { name: /^Áreas de formação: .*Editar$/ }));
    const campo = screen.getByRole("textbox", { name: "Áreas de formação" });
    await user.clear(campo);
    await user.type(campo, "Gerontologia, Libras{Enter}");
    await waitFor(() => expect(ultimo("PATCH")?.corpo).toEqual({ campo: "formacao_areas", valor: ["Gerontologia", "Libras"], versao: 1 }));
    expect(pessoa(banco, "p-01").ficha!.formacao.formacao_areas).toEqual(["Gerontologia", "Libras"]);
  });

  it("cor/raça e deficiência só aparecem pelo revelar, que o servidor registra", async () => {
    const user = userEvent.setup();
    const { ultimo } = abrir("/pessoas/p-05?aba=pessoais");
    const bloco = (await screen.findByRole("heading", { name: "Dados sensíveis" })).closest("section")!;
    expect(within(bloco).getAllByText("Informada")).toHaveLength(2);
    expect(within(bloco).queryByText("Auditiva")).not.toBeInTheDocument();
    await user.click(within(bloco).getByRole("button", { name: "Revelar dados sensíveis" }));
    expect(await within(bloco).findByText("Auditiva")).toBeInTheDocument();
    expect(ultimo("POST /api/v1/pessoas/p-05/revelar")?.corpo).toEqual({ campo: "sensivel" });
    expect(within(bloco).getByRole("button", { name: /^Cor\/raça: / })).toBeInTheDocument();
    expect(within(bloco).getByRole("radio", { name: "Sim" })).toHaveAttribute("aria-checked", "true");
  });

  it("Consulta não vê os sensíveis nem os contatos de emergência", async () => {
    abrir("/pessoas/p-05?aba=pessoais", "consulta");
    expect(await screen.findByText("Seu acesso não inclui os dados sensíveis.")).toBeInTheDocument();
    expect(screen.getByText("Seu acesso não inclui os contatos de emergência.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Revelar dados sensíveis" })).not.toBeInTheDocument();
  });

  it("novo contato de emergência: cria com a chave de idempotência e aparece na lista", async () => {
    const user = userEvent.setup();
    const { pedidos } = abrir("/pessoas/p-02?aba=pessoais");
    const bloco = (await screen.findByRole("heading", { name: "Contatos de emergência" })).closest("section")!;
    await user.click(within(bloco).getByRole("button", { name: "Adicionar" }));
    const janela = await screen.findByRole("dialog", { name: "Novo contato de emergência" });
    const cel = ["11", `9${"8765"}`, "4321"].join(" ");
    await user.type(within(janela).getByRole("textbox", { name: "Nome" }), "Rita Fictícia");
    await user.type(within(janela).getByRole("textbox", { name: "Relação (opcional)" }), "Tia");
    await user.type(within(janela).getByRole("textbox", { name: "Celular" }), cel);
    await user.click(within(janela).getByRole("button", { name: "Adicionar" }));
    expect(await within(bloco).findByText("Rita Fictícia")).toBeInTheDocument();
    const p = pedidos.find((x) => x.chave === "POST /api/v1/pessoas/p-02/contatos-emergencia")!;
    expect(p.corpo).toEqual({ nome: "Rita Fictícia", relacao: "Tia", celular: cel });
    expect(p.idempotencia).toMatch(/^[0-9a-f-]{36}$/);
  });
});

describe("documentos de trabalho", () => {
  it("sim/não vai como booleano", async () => {
    const user = userEvent.setup();
    const { banco, ultimo } = abrir("/pessoas/p-02?aba=trabalho");
    const grupo = await screen.findByRole("radiogroup", { name: "Recebe seguro-desemprego" });
    await user.click(within(grupo).getByRole("radio", { name: "Sim" }));
    await waitFor(() => expect(ultimo("PATCH")?.corpo).toEqual({ campo: "seguro_desemprego", valor: true, versao: 1 }));
    expect(pessoa(banco, "p-02").ficha!.trabalho.seguro_desemprego).toBe(true);
  });

  it("PIS mascarado; revelar mostra com a máscara do eSocial", async () => {
    const user = userEvent.setup();
    const { banco } = abrir("/pessoas/p-02?aba=trabalho");
    const pis = pessoa(banco, "p-02").ficha!.trabalho.pis!;
    expect(await screen.findByText(`••••${pis.slice(-2)}`)).toBeInTheDocument();
    await user.click(screen.getAllByRole("button", { name: "Revelar" })[0]!);
    expect(await screen.findByText(`${pis.slice(0, 3)}.${pis.slice(3, 8)}.${pis.slice(8, 10)}-${pis.slice(10)}`)).toBeInTheDocument();
  });
});

describe("dependentes", () => {
  it("lista com idade; novo dependente com a relação do domínio", async () => {
    const user = userEvent.setup();
    const { ultimo } = abrir("/pessoas/p-01?aba=dependentes");
    expect(await screen.findByText("Lucas Fictícia")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Adicionar dependente" }));
    const janela = await screen.findByRole("dialog", { name: "Novo dependente" });
    await user.type(within(janela).getByRole("textbox", { name: "Nome" }), "Davi Fictícia");
    await user.click(within(janela).getByRole("radio", { name: "Cônjuge" }));
    await user.click(within(janela).getByRole("button", { name: "Adicionar" }));
    expect(await screen.findByText("Davi Fictícia")).toBeInTheDocument();
    expect(ultimo("POST")?.corpo).toEqual({ nome: "Davi Fictícia", relacao: "conjuge", data_nascimento: null, cpf: null });
  });
});

describe("vínculo e contrato", () => {
  it("campo do vínculo grava com a versão do vínculo; sim/não como booleano", async () => {
    const user = userEvent.setup();
    const { banco, ultimo } = abrir("/pessoas/p-02?aba=vinculo");
    const grupo = await screen.findByRole("radiogroup", { name: "Primeiro emprego" });
    await user.click(within(grupo).getByRole("radio", { name: "Sim" }));
    const v = pessoa(banco, "p-02").vinculos[0]!;
    await waitFor(() => expect(ultimo("PATCH")).toMatchObject({ chave: `PATCH /api/v1/vinculos/${v.id}`, corpo: { campo: "primeiro_emprego", valor: true, versao: 1 } }));
    expect(v.ficha!.primeiro_emprego).toBe(true);
  });

  it("experiência com prorrogação; prorrogar de novo manda a data da prorrogação", async () => {
    const user = userEvent.setup();
    const { banco, ultimo } = abrir("/pessoas/p-06?aba=vinculo");
    const secao = await screen.findByRole("region", { name: "Período de experiência" });
    expect(within(secao).getByText("45 dias")).toBeInTheDocument();
    expect(within(secao).getByText("1ª prorrogação")).toBeInTheDocument();
    await user.click(within(secao).getByRole("button", { name: "Prorrogar" }));
    const janela = await screen.findByRole("dialog", { name: "Prorrogar experiência" });
    await user.click(within(janela).getByRole("button", { name: "Prorrogar" }));
    expect(await screen.findByText(/^Experiência prorrogada até/)).toBeInTheDocument();
    const v = pessoa(banco, "p-06").vinculos[0]!;
    expect(ultimo("POST")).toMatchObject({ chave: `POST /api/v1/vinculos/${v.id}/experiencia/prorrogacoes`, corpo: { data_prorrogacao: HOJE, observacao: null } });
    expect(v.ficha!.experiencia!.prorrogacoes).toHaveLength(2);
  });
});

describe("benefícios, férias e afastamentos", () => {
  it("encerrar um benefício manda o registro inteiro com a versão", async () => {
    const user = userEvent.setup();
    const { banco, ultimo } = abrir("/pessoas/p-01?aba=beneficios");
    await user.click(await screen.findByRole("button", { name: "Encerrar Vale-transporte" }));
    const janela = await screen.findByRole("dialog", { name: "Encerrar vale-transporte" });
    await user.click(within(janela).getByRole("button", { name: "Encerrar" }));
    expect(await screen.findByText(/^Benefício encerrado em/)).toBeInTheDocument();
    const bn = pessoa(banco, "p-01").vinculos[0]!.ficha!.beneficios.find((x) => x.tipo === "vt")!;
    expect(ultimo("PATCH")).toMatchObject({ chave: `PATCH /api/v1/beneficios/${bn.id}`, corpo: { tipo: "vt", fim: HOJE, versao: 1 } });
    expect(bn.fim).toBe(HOJE);
  });

  it("afastamento vigente: a pessoa aparece como Afastada e a aba mostra Em curso", async () => {
    abrir("/pessoas/p-12?aba=ferias");
    expect((await screen.findAllByText("Afastado")).length).toBeGreaterThan(0);
    const bloco = screen.getByRole("heading", { name: "Afastamentos" }).closest("section")!;
    expect(within(bloco).getByText("Afastamento por doença")).toBeInTheDocument();
    expect(within(bloco).getByText("Em curso")).toBeInTheDocument();
  });

  it("registrar férias usa o tipo de efeito férias e manda os dados próprios", async () => {
    const user = userEvent.setup();
    const { ultimo } = abrir("/pessoas/p-02?aba=ferias");
    await user.click(await screen.findByRole("button", { name: "Registrar férias" }));
    const janela = await screen.findByRole("dialog", { name: "Registrar férias" });
    await user.click(within(janela).getByRole("switch", { name: "Abono pecuniário" }));
    await user.click(within(janela).getByRole("button", { name: "Registrar" }));
    expect(await screen.findByText("Férias registradas.")).toBeInTheDocument();
    expect(ultimo("POST")?.corpo).toMatchObject({ tipo_id: "to-ferias", inicio: HOJE, ferias: { dias: 30, abono_pecuniario: true } });
  });
});

describe("documentos", () => {
  const pdf = () => new File([new Uint8Array([0x25, 0x50, 0x44, 0x46, 0x2d, 0x31])], "certificado.pdf", { type: "application/pdf" });

  it("lista com categoria e validade; vencido em destaque", async () => {
    abrir("/pessoas/p-02?aba=documentos");
    expect(await screen.findByText("ASO periódico")).toBeInTheDocument();
    expect(screen.getByText(/^Vencido em/)).toBeInTheDocument();
    expect(screen.getByText("Contrato e aditivos")).toBeInTheDocument();
  });

  it("anexar: categoria que exige validade cobra a data; depois envia os bytes e registra", async () => {
    const user = userEvent.setup();
    const { pedidos } = abrir("/pessoas/p-02?aba=documentos");
    await screen.findByText("ASO periódico");
    await user.upload(screen.getByTestId("entrada-arquivo"), pdf());
    const janela = await screen.findByRole("dialog", { name: "Anexar documento" });
    expect(within(janela).getByRole("textbox", { name: "Título" })).toHaveValue("certificado");
    await user.click(within(janela).getByRole("button", { name: /^Categoria:/ }));
    await user.click(screen.getByRole("option", { name: /^ASO/ }));
    await user.click(within(janela).getByRole("button", { name: "Anexar" }));
    expect(await within(janela).findByText("ASO pede a validade.")).toBeInTheDocument();
    expect(pedidos.some((p) => p.chave === "POST /api/v1/arquivos")).toBe(false);

    await user.type(within(janela).getByRole("textbox", { name: "Validade" }), "15/06/2027");
    await user.click(within(janela).getByRole("button", { name: "Anexar" }));
    expect(await screen.findByText("Documento anexado.")).toBeInTheDocument();
    expect(pedidos.map((p) => p.chave)).toEqual(["POST /api/v1/arquivos", "POST /api/v1/pessoas/p-02/documentos"]);
    expect(pedidos[1]!.corpo).toMatchObject({ categoria_id: "cat-aso", titulo: "certificado", valido_ate: "2027-06-15", nome_original: "certificado.pdf" });
    expect(await screen.findByText("certificado")).toBeInTheDocument();
  });
});
