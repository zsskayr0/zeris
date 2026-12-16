// Perfil da pessoa: cabeçalho, abas, edição A (com desfazer e conflito), B (vigência), C (ƒ), desligar e histórico.
// Só dados fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { type Banco, criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-07";

function abrir(caminho: string, papel: "direcao" | "administrativo" | "consulta" = "administrativo", preparar?: (b: Banco) => void, extras: Record<string, (req: Request, params: Record<string, string>) => unknown> = {}) {
  const banco: Banco = criarBanco(HOJE);
  preparar?.(banco);
  const corpos: Array<{ chave: string; corpo: unknown }> = [];
  const rotas = rotasPessoas(banco, { papel });
  const comCorpo = Object.fromEntries(
    Object.entries(rotas).map(([chave, f]) => [
      chave,
      async (req: Request, params: Record<string, string>) => {
        if (req.method !== "GET") corpos.push({ chave: `${req.method} ${new URL(req.url).pathname}`, corpo: await req.clone().json().catch(() => null) });
        return f(req, params);
      },
    ]),
  );
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario(papel), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...comCorpo,
    ...extras,
  });
  const app = criarApp(createMemoryHistory({ initialEntries: [caminho] }));
  render(<App app={app} />);
  return { app, banco, corpos };
}

const pessoa = (b: Banco, id: string) => b.pessoas.find((p) => p.id === id)!;

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => vi.useRealTimers());

describe("perfil", () => {
  it("com usuário ligado, o cabeçalho mostra o login e usa a foto dele", async () => {
    const banco = criarBanco(HOJE);
    const rotas = rotasPessoas(banco, { papel: "administrativo" });
    servidorFalso({
      "GET /health/ready": pronto,
      "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario("administrativo"), foto: null } }),
      "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
      ...rotas,
      "GET /api/v1/pessoas/:id": async (req, params) => {
        const r = await rotas["GET /api/v1/pessoas/:id"]!(req, params);
        return { ...r, corpo: { ...(r.corpo as object), usuario: { id: "u-alice", login: "alice.f", nome: "Alice", ativo: true, foto: "f1" } } };
      },
    });
    render(<App app={criarApp(createMemoryHistory({ initialEntries: ["/pessoas/p-01"] }))} />);
    await screen.findByRole("heading", { level: 1, name: "Alice Fictícia" });
    expect(screen.getByText("alice.f")).toBeInTheDocument();
    expect(screen.getByText(/Usuário:/)).toBeInTheDocument();
    expect(document.querySelector('img[src*="/api/v1/usuarios/u-alice/foto"]')).not.toBeNull();
  });

  it("cabeçalho com situação, vínculo em texto, cargo e equipe; abas da F1", async () => {
    abrir("/pessoas/p-01");
    expect(await screen.findByRole("heading", { level: 1, name: "Alice Fictícia" })).toBeInTheDocument();
    expect(screen.getAllByText("Ativo").length).toBeGreaterThan(0);
    expect(screen.getAllByText("CLT").length).toBeGreaterThan(0);
    expect(screen.getByText(/Técnico\(a\) de enfermagem/, { selector: "p" })).toBeInTheDocument();
    expect(screen.getByText(/Na casa há 7a 11m/)).toBeInTheDocument();
    const abas = screen.getAllByRole("tab").map((t) => t.textContent);
    expect(abas).toEqual([
      "Visão geral",
      "Dados pessoais",
      "Documentos de trabalho e bancário",
      "Vínculo e contrato",
      "Dependentes",
      "Benefícios",
      "Pagamentos",
      "Férias e afastamentos",
      "Escala",
      "Ocorrências",
      "Documentos",
      "Histórico",
    ]);
  });

  it("readmitida: mostra o número do vínculo e o mês da readmissão", async () => {
    abrir("/pessoas/p-06");
    expect(await screen.findByText(/2º vínculo \(readmissão em 03\/2026\)/)).toBeInTheDocument();
  });

  it("Direção corrige a matrícula de um vínculo, com motivo; a correção vai para o histórico", async () => {
    const user = userEvent.setup();
    const { banco, corpos } = abrir("/pessoas/p-06?aba=vinculo", "direcao");
    await user.click(await screen.findByRole("button", { name: "Corrigir a matrícula do 2º vínculo" }));
    const dlg = await screen.findByRole("dialog", { name: "Corrigir matrícula" });
    const campo = within(dlg).getByRole("textbox", { name: "Matrícula certa" });
    expect(campo).toHaveValue("27");
    await user.click(within(dlg).getByRole("button", { name: "Corrigir" }));
    expect(within(dlg).getByText("É a matrícula atual. Informe o número certo.")).toBeInTheDocument();
    await user.clear(campo);
    await user.type(campo, "2");
    await user.click(within(dlg).getByRole("button", { name: "Corrigir" }));
    expect(within(dlg).getByText("Informe o motivo da correção.")).toBeInTheDocument();
    await user.type(within(dlg).getByRole("textbox", { name: "Motivo" }), "Número digitado errado na readmissão");
    await user.click(within(dlg).getByRole("button", { name: "Corrigir" }));
    // #2 é do 1º vínculo: o servidor recusa e o campo explica.
    expect(await within(dlg).findByText("A matrícula #2 já é de outro vínculo.")).toBeInTheDocument();
    await user.clear(campo);
    await user.type(campo, "40");
    await user.click(within(dlg).getByRole("button", { name: "Corrigir" }));
    expect(await screen.findByText("Matrícula corrigida para #40.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({
      chave: "PATCH /api/v1/vinculos/v-p-06-2/matricula",
      corpo: { matricula: 40, motivo: "Número digitado errado na readmissão", versao: expect.any(Number) },
    });
    expect(pessoa(banco, "p-06").vinculos.map((v) => v.matricula)).toContain(40);
    expect(screen.getByRole("button", { name: /^2º vínculo/ })).toHaveTextContent("#40");
  });

  it("a correção libera o número anterior, aceita o 0 e avisa que o número atual fica livre", async () => {
    const user = userEvent.setup();
    const { banco } = abrir("/pessoas/p-06?aba=vinculo", "direcao");
    await user.click(await screen.findByRole("button", { name: "Corrigir a matrícula do 2º vínculo" }));
    const dlg = await screen.findByRole("dialog", { name: "Corrigir matrícula" });
    expect(within(dlg).getByText(/O número atual fica livre para outra pessoa\./)).toBeInTheDocument();
    const campo = within(dlg).getByRole("textbox", { name: "Matrícula certa" });
    await user.clear(campo);
    await user.type(campo, "0");
    await user.type(within(dlg).getByRole("textbox", { name: "Motivo" }), "Número da casa");
    await user.click(within(dlg).getByRole("button", { name: "Corrigir" }));
    expect(await screen.findByText("Matrícula corrigida para #0.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /^2º vínculo/ })).toHaveTextContent("#0");
    expect(banco.matriculasUsadas).not.toContain(27);
    expect(banco.matriculasUsadas).toContain(0);
  });

  it("só a Direção vê o Corrigir da matrícula", async () => {
    abrir("/pessoas/p-06?aba=vinculo", "administrativo");
    await screen.findByRole("button", { name: /^2º vínculo/ });
    expect(screen.queryByRole("button", { name: /Corrigir a matrícula/ })).not.toBeInTheDocument();
  });

  it("matrícula por vínculo: a atual em destaque, a antiga discreta com o período, e cada cartão com a sua", async () => {
    abrir("/pessoas/p-06?aba=vinculo");
    const cab = (await screen.findByRole("heading", { level: 1, name: /Fábio/ })).closest("header")!;
    expect(within(cab).getByText("#27")).toBeInTheDocument();
    expect(within(cab).getByText(/^antes/).closest("p")).toHaveTextContent("antes #2 · 2019–2021");
    const primeiro = await screen.findByRole("button", { name: /^1º vínculo/ });
    expect(primeiro).toHaveTextContent("#2");
    expect(screen.getByRole("button", { name: /^2º vínculo/ })).toHaveTextContent("#27");
  });

  it("abas pelo teclado, com a aba na URL", async () => {
    const user = userEvent.setup();
    const { app } = abrir("/pessoas/p-01");
    const geral = await screen.findByRole("tab", { name: "Visão geral" });
    geral.focus();
    await user.keyboard("{ArrowRight}");
    await waitFor(() => expect(app.router.state.location.search).toMatchObject({ aba: "pessoais" }));
    expect(screen.getByRole("tab", { name: "Dados pessoais" })).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("tabpanel")).toHaveTextContent("Identificação");
    await user.keyboard("{End}");
    await waitFor(() => expect(app.router.state.location.search).toMatchObject({ aba: "historico" }));
  });
});

describe("classe A", () => {
  it("clicar, digitar, Enter: grava com a versão; o aviso oferece Desfazer", async () => {
    const user = userEvent.setup();
    const { banco, corpos } = abrir("/pessoas/p-01?aba=pessoais");
    await user.click(await screen.findByRole("button", { name: /^Apelido: vazio\. Editar$/ }));
    await user.type(screen.getByRole("textbox", { name: "Apelido" }), "Lili{Enter}");
    expect(await screen.findByText("Salvo.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({ chave: "PATCH /api/v1/pessoas/p-01", corpo: { campo: "apelido", valor: "Lili", versao: 1 } });
    expect(pessoa(banco, "p-01").apelido).toBe("Lili");
    await user.click(screen.getByRole("button", { name: "Desfazer" }));
    await waitFor(() => expect(pessoa(banco, "p-01").apelido).toBeNull());
    expect(corpos.at(-1)?.corpo).toEqual({ campo: "apelido", valor: null, versao: 2 });
  });

  it("Esc cancela sem gravar", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("/pessoas/p-01?aba=pessoais");
    await user.click(await screen.findByRole("button", { name: /^Apelido: vazio\. Editar$/ }));
    await user.type(screen.getByRole("textbox", { name: "Apelido" }), "Lili{Escape}");
    expect(screen.queryByRole("textbox", { name: "Apelido" })).not.toBeInTheDocument();
    expect(corpos).toEqual([]);
  });

  it("conflito por campo: mostra quem alterou e deixa escolher", async () => {
    const user = userEvent.setup();
    const { banco } = abrir("/pessoas/p-01?aba=pessoais");
    await user.click(await screen.findByRole("button", { name: /^Apelido: vazio\. Editar$/ }));
    // Outra pessoa grava antes.
    const p = pessoa(banco, "p-01");
    p.apelido = "Alicinha";
    p.versao = 2;
    p.ultimas.apelido = { versao: 2, por: "Bruno Sintético", em: "2026-12-07T17:02:00.000Z" };
    await user.type(screen.getByRole("textbox", { name: "Apelido" }), "Lili{Enter}");
    const alerta = await screen.findByRole("alert");
    expect(alerta).toHaveTextContent("Este campo foi alterado por Bruno Sintético às 14:02 (agora: Alicinha).");
    await user.click(within(alerta).getByRole("button", { name: "Gravar o meu" }));
    await waitFor(() => expect(p.apelido).toBe("Lili"));
    expect(screen.queryByText(/Este campo foi alterado/)).not.toBeInTheDocument();
  });

  it("Consulta só lê: sem edição, sem Mudar, sem Desligar", async () => {
    abrir("/pessoas/p-01", "consulta");
    await screen.findByRole("heading", { level: 1, name: "Alice Fictícia" });
    expect(screen.queryByRole("button", { name: /Editar$/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Mudar/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Mais ações" })).not.toBeInTheDocument();
  });
});

describe("classe B", () => {
  it("mudar cargo a partir de uma data: mudança fecha a anterior na véspera", async () => {
    const user = userEvent.setup();
    const { banco, corpos } = abrir("/pessoas/p-02");
    await user.click(await screen.findByRole("button", { name: "Mudar cargo" }));
    const balao = await screen.findByRole("dialog", { name: "Mudar cargo" });
    await user.click(within(balao).getByRole("button", { name: /^Novo cargo:/ }));
    await user.click(await screen.findByRole("option", { name: /Técnico\(a\) de enfermagem/ }));
    const data = within(balao).getByRole("textbox", { name: "A partir de" });
    await user.tripleClick(data);
    await user.keyboard("01/11/2026");
    await user.tab();
    expect(within(balao).getByText("O anterior valeu até 31/10/2026.")).toBeInTheDocument();
    await user.click(within(balao).getByRole("button", { name: /Salvar/ }));
    expect(await screen.findByText("Cargo alterado a partir de 01/11/2026.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({
      chave: "POST /api/v1/vinculos/v-p-02-1/cargo",
      corpo: { valor: "c-tecnico", a_partir_de: "2026-11-01", tipo: "mudanca", motivo: null, versao: "c1" },
    });
    const cargos = pessoa(banco, "p-02").vinculos[0]!.cargo;
    expect(cargos.map((c) => [c.valor.id, c.inicio, c.fim])).toEqual([
      ["c-cuidador", expect.any(String), "2026-11-01"],
      ["c-tecnico", "2026-11-01", null],
    ]);
  });

  it("cargo antes da admissão: o erro oferece à Direção Corrigir admissão com a data digitada, e o cargo anda junto", async () => {
    const user = userEvent.setup();
    const { banco, corpos } = abrir("/pessoas/p-02", "direcao");
    await user.click(await screen.findByRole("button", { name: "Mudar cargo" }));
    const balao = await screen.findByRole("dialog", { name: "Mudar cargo" });
    await user.click(within(balao).getByRole("button", { name: /^Novo cargo:/ }));
    await user.click(await screen.findByRole("option", { name: /Técnico\(a\) de enfermagem/ }));
    const data = within(balao).getByRole("textbox", { name: "A partir de" });
    await user.tripleClick(data);
    await user.keyboard("15/01/2001");
    await user.tab();
    await user.click(within(balao).getByRole("button", { name: /Salvar/ }));
    expect(await within(balao).findByText(/corrija primeiro a data de admissão/)).toBeInTheDocument();
    await user.click(within(balao).getByRole("button", { name: "Corrigir admissão" }));
    const dlg = await screen.findByRole("dialog", { name: "Corrigir admissão" });
    expect(within(dlg).getByRole("textbox", { name: "Admissão" })).toHaveValue("15/01/2001");
    expect(within(dlg).getByText(/^Cargo.* a valer desde 15\/01\/2001\.$/)).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: "Corrigir" }));
    expect(await screen.findByText("Admissão corrigida para 15/01/2001.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({
      chave: "POST /api/v1/vinculos/v-p-02-1/admissao",
      corpo: { inicio: "2001-01-15", motivo: null, versao: expect.any(Number) },
    });
    const v = pessoa(banco, "p-02").vinculos[0]!;
    expect([v.inicio, v.cargo[0]!.inicio]).toEqual(["2001-01-15", "2001-01-15"]);
  });

  it("Corrigir ao lado da admissão no cartão do vínculo, só para a Direção", async () => {
    const user = userEvent.setup();
    abrir("/pessoas/p-02?aba=vinculo", "direcao");
    await user.click(await screen.findByRole("button", { name: "Corrigir a admissão do 1º vínculo" }));
    expect(await screen.findByRole("dialog", { name: "Corrigir admissão" })).toBeInTheDocument();
  });

  it("sem admissão (D47): os períodos dizem desde a admissão e a pendência fica na linha Admissão", async () => {
    const user = userEvent.setup();
    abrir("/pessoas/p-02?aba=vinculo", "direcao", (b) => {
      const v = pessoa(b, "p-02").vinculos[0]!;
      const antiga = v.inicio;
      v.inicio = null;
      for (const x of [...v.cargo, ...v.escala]) if (x.inicio === antiga) (x as { inicio: string | null }).inicio = null;
    });
    const cartao = await screen.findByRole("button", { name: /^1º vínculo/ });
    expect(cartao).toHaveTextContent("desde a admissão · em aberto");
    expect(screen.getAllByText("desde a admissão").length).toBeGreaterThan(0);
    expect(screen.getAllByText("a confirmar")).toHaveLength(1);
    expect(screen.queryByRole("button", { name: /Admissão a confirmar/ })).not.toBeInTheDocument();
    await user.click(cartao);
    await user.click(screen.getByRole("button", { name: /Admissão a confirmar → Corrigir/ }));
    expect(await screen.findByRole("dialog", { name: "Corrigir admissão" })).toBeInTheDocument();
  });

  it("o Administrativo vê o erro de antes da admissão, sem o Corrigir", async () => {
    const user = userEvent.setup();
    abrir("/pessoas/p-02?aba=vinculo", "administrativo");
    await screen.findByRole("button", { name: /^1º vínculo/ });
    expect(screen.queryByRole("button", { name: /Corrigir a admissão/ })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Mudar cargo" }));
    const balao = await screen.findByRole("dialog", { name: "Mudar cargo" });
    const data = within(balao).getByRole("textbox", { name: "A partir de" });
    await user.tripleClick(data);
    await user.keyboard("15/01/2001");
    await user.tab();
    await user.click(within(balao).getByRole("button", { name: /Salvar/ }));
    expect(await within(balao).findByText(/corrija primeiro a data de admissão/)).toBeInTheDocument();
    expect(within(balao).queryByRole("button", { name: "Corrigir admissão" })).not.toBeInTheDocument();
  });

  it("valor + Enter + Enter: data futura vira mudança agendada, com chip", async () => {
    const user = userEvent.setup();
    abrir("/pessoas/p-05");
    await user.click(await screen.findByRole("button", { name: "Mudar escala" }));
    const balao = await screen.findByRole("dialog", { name: "Mudar escala" });
    // Equipe: o padrão é o 1º do mês seguinte (futuro).
    expect(within(balao).getByText("Fica agendada: até lá, vale o atual.")).toBeInTheDocument();
    within(balao).getByRole("button", { name: /^Nova escala:/ }).focus();
    await user.keyboard("{Enter}");
    expect(await screen.findByText("Mudança agendada para 01/01/2027.")).toBeInTheDocument();
    expect(await screen.findByText(/Mudança agendada:/)).toBeInTheDocument();
  });

  it("correção de salário pede motivo", async () => {
    const user = userEvent.setup();
    abrir("/pessoas/p-04");
    await user.click(await screen.findByRole("button", { name: "Mudar salário" }));
    const balao = await screen.findByRole("dialog", { name: "Mudar salário" });
    await user.type(within(balao).getByRole("textbox", { name: "Novo valor (R$)" }), "3.150,00");
    await user.click(within(balao).getByRole("radio", { name: "É uma correção" }));
    expect(within(balao).getByRole("textbox", { name: "Motivo" })).toBeInTheDocument();
    await user.click(within(balao).getByRole("button", { name: /Salvar/ }));
    expect(await within(balao).findByText("Informe o motivo da correção.")).toBeInTheDocument();
    await user.type(within(balao).getByRole("textbox", { name: "Motivo" }), "Valor digitado errado");
    await user.click(within(balao).getByRole("button", { name: /Salvar/ }));
    expect(await screen.findByText("Salário corrigido.")).toBeInTheDocument();
  });
});

describe("visibilidade e revelar", () => {
  it("Consulta: dados pessoais, salário e bancário aparecem como sem acesso, não como vazios", async () => {
    const user = userEvent.setup();
    abrir("/pessoas/p-01?aba=pessoais", "consulta");
    await screen.findByRole("heading", { level: 1, name: "Alice Fictícia" });
    expect(screen.getAllByText("Sem acesso").length).toBeGreaterThanOrEqual(5);
    await user.click(screen.getByRole("tab", { name: "Documentos de trabalho e bancário" }));
    expect(await screen.findByText("Seu acesso não inclui os dados bancários.")).toBeInTheDocument();
    await user.click(screen.getByRole("tab", { name: "Visão geral" }));
    expect(await screen.findByText("Cargo")).toBeInTheDocument();
    expect(screen.queryByText("Salário")).not.toBeInTheDocument();
  });

  it("bancário vem mascarado; Revelar pede ao servidor", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("/pessoas/p-01?aba=trabalho");
    expect(await screen.findByText("••••00")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Revelar dados bancários" }));
    expect(await screen.findByText("20000-0")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({ chave: "POST /api/v1/pessoas/p-01/revelar", corpo: { campo: "bancario" } });
  });
});

describe("adicionar período", () => {
  it("lança o período de cargo numa chamada só, com a prévia da linha do tempo", async () => {
    const user = userEvent.setup();
    let corpo: unknown = null;
    const { banco } = abrir("/pessoas/p-06?aba=vinculo", "administrativo", undefined, {
      "POST /api/v1/vinculos/:id/cargo/periodo": async (req) => {
        corpo = await req.json();
        return { status: 200, corpo: await (await fetch("/api/v1/pessoas/p-06")).json() };
      },
    });
    const cargos = (await (await fetch("/api/v1/cargos")).json()) as Array<{ id: string; nome: string }>;
    await user.click((await screen.findAllByRole("button", { name: "Adicionar período de cargo" }))[0]!);
    const dlg = await screen.findByRole("dialog", { name: "Período · Cargo" });
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    expect(within(dlg).getByText("Escolha o valor.")).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: /^Cargo:/ }));
    await user.click(await screen.findByRole("option", { name: cargos[0]!.nome }));
    expect(within(dlg).getByRole("list", { name: "Como fica" })).toHaveTextContent(cargos[0]!.nome);
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    expect(await screen.findByText("Período salvo.")).toBeInTheDocument();
    expect(corpo).toMatchObject({ valor: cargos[0]!.id, inicio: expect.stringMatching(/^\d{4}-\d{2}-\d{2}$/), versao: expect.any(String) });
    expect(corpo).not.toHaveProperty("fim");
    expect(banco.pessoas.length).toBeGreaterThan(0);
  });

  it("Consulta não vê o botão", async () => {
    abrir("/pessoas/p-06?aba=vinculo", "consulta");
    await screen.findByText("Cargos");
    expect(screen.queryByRole("button", { name: /Adicionar período/ })).not.toBeInTheDocument();
  });
});

describe("correção do CPF", () => {
  // CPF sintético montado aqui: o repositório não leva CPF escrito (ADR 0016).
  const comDigitos = (base: string) => {
    let d = base;
    for (const n of [9, 10]) {
      const resto = ([...d].reduce((t, x, i) => t + Number(x) * (n + 1 - i), 0) * 10) % 11;
      d += String(resto === 10 ? 0 : resto);
    }
    return d;
  };

  it("salva o CPF novo sem motivo; inválido não sai; vazio apaga", async () => {
    const user = userEvent.setup();
    const { banco, corpos } = abrir("/pessoas/p-01?aba=pessoais");
    const novo = comDigitos("123123123");
    await user.click(await screen.findByRole("button", { name: "Corrigir CPF" }));
    let dlg = await screen.findByRole("dialog", { name: "CPF" });
    await user.type(within(dlg).getByLabelText("CPF novo"), "123");
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    expect(within(dlg).getByText("CPF inválido. Confira os dígitos.")).toBeInTheDocument();
    expect(corpos).toHaveLength(0);
    // CPF de outra pessoa: o texto é o da correção, não o da readmissão.
    await user.clear(within(dlg).getByLabelText("CPF novo"));
    await user.type(within(dlg).getByLabelText("CPF novo"), pessoa(banco, "p-02").cpf!);
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    expect(await within(dlg).findByText("CPF já cadastrado em outra pessoa.")).toBeInTheDocument();
    await user.clear(within(dlg).getByLabelText("CPF novo"));
    await user.type(within(dlg).getByLabelText("CPF novo"), novo);
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    expect(await screen.findByText("CPF salvo.")).toBeInTheDocument();
    expect(corpos.at(-1)!.corpo).toMatchObject({ campo: "cpf", valor: novo });
    expect(pessoa(banco, "p-01").cpf).toBe(novo);

    await user.click(screen.getByRole("button", { name: "Corrigir CPF" }));
    dlg = await screen.findByRole("dialog", { name: "CPF" });
    expect(within(dlg).getByText("Vazio apaga o CPF.")).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    expect(await screen.findByRole("button", { name: "Adicionar CPF" })).toBeInTheDocument();
    expect(corpos.at(-1)!.corpo).toMatchObject({ campo: "cpf", valor: null });
  });

  it("Consulta não corrige", async () => {
    abrir("/pessoas/p-01?aba=pessoais", "consulta");
    await screen.findByRole("heading", { level: 1, name: "Alice Fictícia" });
    expect(screen.queryByRole("button", { name: "Corrigir CPF" })).not.toBeInTheDocument();
  });
});

describe("classe B: salário e conflito de vigência", () => {
  it("salário individual vazio volta a valer o do cargo", async () => {
    const user = userEvent.setup();
    const { corpos } = abrir("/pessoas/p-04");
    await user.click(await screen.findByRole("button", { name: "Mudar salário" }));
    const balao = await screen.findByRole("dialog", { name: "Mudar salário" });
    expect(within(balao).getByText("Vazio: volta a valer o salário do cargo.")).toBeInTheDocument();
    await user.click(within(balao).getByRole("button", { name: /Salvar/ }));
    expect(await screen.findByText(/Salário alterado a partir de/)).toBeInTheDocument();
    expect(corpos.at(-1)?.corpo).toMatchObject({ valor: null, tipo: "mudanca", versao: "s1" });
    expect(await screen.findByText("do cargo", { exact: false })).toBeInTheDocument();
  });

  it("outra pessoa mudou a série: 409 mostra o erro e relê o perfil", async () => {
    const user = userEvent.setup();
    const { banco } = abrir("/pessoas/p-02");
    await user.click(await screen.findByRole("button", { name: "Mudar cargo" }));
    const balao = await screen.findByRole("dialog", { name: "Mudar cargo" });
    pessoa(banco, "p-02").vinculos[0]!.versoes.cargo = 9;
    await user.click(within(balao).getByRole("button", { name: /Salvar/ }));
    expect(await within(balao).findByText(/o histórico mudou desde a leitura/)).toBeInTheDocument();
  });
});

describe("classe C, desligar e histórico", () => {
  it("o ƒ explica a conta", async () => {
    abrir("/pessoas/p-01?aba=pessoais");
    const user = userEvent.setup();
    const f = await screen.findByRole("img", { name: "Idade: calculado" });
    await user.hover(f);
    expect(await screen.findByRole("tooltip")).toHaveTextContent(/Calculada pela data de nascimento/);
    expect(f).toHaveAccessibleDescription(/Calculada pela data de nascimento/);
  });

  it("desligar pede o motivo e registra o último dia", async () => {
    const user = userEvent.setup();
    const { banco } = abrir("/pessoas/p-01");
    await user.click(await screen.findByRole("button", { name: "Mais ações" }));
    await user.click(await screen.findByRole("menuitem", { name: "Desligar" }));
    const dlg = await screen.findByRole("dialog", { name: "Desligar Alice Fictícia" });
    await user.click(within(dlg).getByRole("button", { name: "Desligar" }));
    expect(await within(dlg).findByText("Informe o motivo do desligamento.")).toBeInTheDocument();
    await user.type(within(dlg).getByRole("textbox", { name: "Motivo" }), "Pedido de demissão");
    await user.click(within(dlg).getByRole("button", { name: "Desligar" }));
    expect(await screen.findByText("Desligamento registrado.")).toBeInTheDocument();
    expect(pessoa(banco, "p-01").vinculos[0]!.encerramento).toBe(HOJE);
  });

  it("histórico: a data do fato manda; correções ficam ocultas até ligar", async () => {
    const user = userEvent.setup();
    abrir("/pessoas/p-01?aba=historico", "administrativo", (b) => {
      pessoa(b, "p-01").extras.push({
        id: "hx-1",
        acao: "correcao",
        campo: "cargo",
        antes: "Técnico(a) de enfermagem",
        depois: "Enfermeiro(a)",
        data: "2026-06-01",
        registrado_em: "2026-06-03T12:00:00.000Z",
        usuario: "Ana Sintética",
        motivo: "Digitado errado",
      });
    });
    expect(await screen.findByText(/Cargo: Cuidador\(a\) de idosos → Técnico\(a\) de enfermagem/)).toBeInTheDocument();
    expect(screen.queryByText(/^Correção ·/)).not.toBeInTheDocument();
    await user.click(screen.getByRole("switch", { name: "Mostrar correções" }));
    expect(await screen.findByText("Correção · Cargo: Técnico(a) de enfermagem → Enfermeiro(a)")).toBeInTheDocument();
    expect(screen.getByText("Motivo: Digitado errado")).toBeInTheDocument();
    expect(screen.getAllByText(/Registrado em .* por Ana Sintética/).length).toBeGreaterThan(0);
  });
});
