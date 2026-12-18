// Vínculo e contrato (D53): linha do tempo, edição direta do vínculo, tabelas editáveis das séries, excluir linha com
// lacuna e as ofertas de ajuste do servidor (confirmar_apagar, encurtar). Só dados fictícios; o servidor é falso.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { type Banco, criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-07";
type Rota = (req: Request, params: Record<string, string>) => unknown;

function abrir(caminho: string, papel: "direcao" | "administrativo" = "direcao", extras: Record<string, Rota> = {}) {
  const banco: Banco = criarBanco(HOJE);
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario(papel), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...rotasPessoas(banco, { papel }),
    ...extras,
  });
  render(<App app={criarApp(createMemoryHistory({ initialEntries: [caminho] }))} />);
  return banco;
}
const perfil = async (id: string) => ({ status: 200, corpo: await (await fetch(`/api/v1/pessoas/${id}`)).json() });
const conflito = (erro: string, mensagem: string, dados: unknown) => ({ status: 409, corpo: { erro, mensagem, dados } });

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => vi.useRealTimers());

describe("linha do tempo e edição do vínculo", () => {
  it("mostra a linha do tempo dos vínculos; a Direção reabre o vínculo encerrado", async () => {
    const user = userEvent.setup();
    const corpos: unknown[] = [];
    abrir("/pessoas/p-10?aba=vinculo", "direcao", {
      "PATCH /api/v1/vinculos/:id": async (req) => {
        corpos.push(await req.json());
        return perfil("p-10");
      },
    });
    expect(await screen.findByRole("region", { name: "Linha do tempo dos vínculos" })).toBeInTheDocument();
    await user.click(await screen.findByRole("button", { name: "Editar o 1º vínculo" }));
    const dlg = await screen.findByRole("dialog", { name: "Editar o 1º vínculo" });
    await user.click(within(dlg).getByRole("radio", { name: "Em aberto" }));
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    await screen.findByText("Vínculo salvo.");
    expect(corpos[0]).toMatchObject({ datas: { encerramento: null, encerramento_desconhecido: false }, versao: expect.any(Number) });
  });

  it("confirmar_apagar mostra as linhas que serão apagadas e Confirmar repete com confirmar: true", async () => {
    const user = userEvent.setup();
    const corpos: Array<Record<string, unknown>> = [];
    abrir("/pessoas/p-02?aba=vinculo", "direcao", {
      "PATCH /api/v1/vinculos/:id": async (req) => {
        const corpo = (await req.json()) as Record<string, unknown>;
        corpos.push(corpo);
        if (!corpo.confirmar) return conflito("confirmar_apagar", "isto apaga linhas", { apagar: [{ serie: "vinculo_cargo", id: "l-1", inicio: "2019-03-07", fim: "2024-01-14", valor: "Diretor", texto: "linha de cargo Diretor (07/03/2019–13/01/2024)" }] });
        return perfil("p-02");
      },
    });
    await user.click(await screen.findByRole("button", { name: "Editar o 1º vínculo" }));
    const dlg = await screen.findByRole("dialog", { name: "Editar o 1º vínculo" });
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    const lista = await within(dlg).findByRole("list", { name: "Linhas que serão apagadas" });
    expect(lista).toHaveTextContent("linha de cargo Diretor");
    await user.click(within(dlg).getByRole("button", { name: "Confirmar" }));
    await screen.findByText("Vínculo salvo.");
    expect(corpos.map((c) => c.confirmar)).toEqual([undefined, true]);
  });

  it("vínculos coincidentes: o botão encurta o outro vínculo e salva de novo", async () => {
    const user = userEvent.setup();
    const chamadas: Array<{ id: string; corpo: Record<string, unknown> }> = [];
    abrir("/pessoas/p-02?aba=vinculo", "direcao", {
      "PATCH /api/v1/vinculos/:id": async (req, params) => {
        const corpo = (await req.json()) as Record<string, unknown>;
        chamadas.push({ id: params.id!, corpo });
        if (params.id === "v-p-02-1" && chamadas.filter((c) => c.id === "v-p-02-1").length === 1)
          return conflito("vinculos_sobrepostos", "este período coincide com o do vínculo informal #19", { vinculo: { id: "v-outro", tipo: "informal", matricula: 19, datas: { inicio: "2019-03-07", encerramento: null, encerramento_desconhecido: false } }, ajuste: { encurtar_vinculo_ate: "2026-05-31" } });
        return perfil("p-02");
      },
    });
    await user.click(await screen.findByRole("button", { name: "Editar o 1º vínculo" }));
    const dlg = await screen.findByRole("dialog", { name: "Editar o 1º vínculo" });
    await user.click(within(dlg).getByRole("button", { name: "Salvar" }));
    await user.click(await within(dlg).findByRole("button", { name: "Encurtar o outro vínculo até 31/05/2026" }));
    await screen.findByText("Vínculo salvo.");
    expect(chamadas.map((c) => c.id)).toEqual(["v-p-02-1", "v-outro", "v-p-02-1"]);
    expect(chamadas[1]!.corpo).toMatchObject({ datas: { encerramento: "2026-05-31", encerramento_desconhecido: false } });
  });

  it("vínculo em uso não se exclui: mostra o que usa", async () => {
    const user = userEvent.setup();
    abrir("/pessoas/p-02?aba=vinculo", "direcao", {
      "DELETE /api/v1/vinculos/:id": () => conflito("vinculo_em_uso", "o vínculo já tem uso", { usos: [{ nome: "ocorrências", quantidade: 3 }] }),
    });
    await user.click(await screen.findByRole("button", { name: "Editar o 1º vínculo" }));
    const dlg = await screen.findByRole("dialog", { name: "Editar o 1º vínculo" });
    await user.click(within(dlg).getByRole("button", { name: "Excluir vínculo" }));
    await user.click(within(dlg).getByRole("button", { name: "Confirmar exclusão do vínculo" }));
    expect(await within(dlg).findByRole("list", { name: "O que usa o vínculo" })).toHaveTextContent("ocorrências: 3");
  });
});

describe("séries em tabela", () => {
  it("edita uma linha e grava a lista final no PUT, com o id mantido", async () => {
    const user = userEvent.setup();
    const corpos: Array<{ linhas: Array<Record<string, unknown>> }> = [];
    const banco = abrir("/pessoas/p-06?aba=vinculo", "administrativo", {
      "PUT /api/v1/vinculos/:id/cargo": async (req) => {
        corpos.push((await req.json()) as never);
        return perfil("p-06");
      },
    });
    const cargos = (await (await fetch("/api/v1/cargos")).json()) as Array<{ id: string; nome: string; ativo: boolean }>;
    const antigo = banco.pessoas.find((p) => p.id === "p-06")!.vinculos[0]!.cargo.at(-1)!;
    await user.click(await screen.findByRole("button", { name: "Editar linhas de cargos" }));
    const form = await screen.findByRole("form", { name: "Editar linhas de cargos" });
    const outro = cargos.find((c) => c.ativo && c.id !== antigo.valor.id)!;
    await user.click(within(form).getAllByRole("button", { name: /^Cargo:/ })[0]!);
    await user.click(await screen.findByRole("option", { name: outro.nome }));
    await user.click(within(form).getByRole("button", { name: "Salvar linhas" }));
    await screen.findByText("Linhas salvas.");
    expect(corpos).toHaveLength(1);
    expect(corpos[0]!.linhas.at(-1)).toMatchObject({ id: antigo.id, valor: { cargo_id: outro.id } });
  });

  it("o botão de ajuste encurta a linha que sobrepõe e salva de novo", async () => {
    const user = userEvent.setup();
    const corpos: Array<{ linhas: Array<{ inicio: string; fim?: string | null }> }> = [];
    const banco = abrir("/pessoas/p-01?aba=vinculo", "administrativo", {
      "PUT /api/v1/vinculos/:id/cargo": async (req) => {
        corpos.push((await req.json()) as never);
        if (corpos.length === 1)
          return conflito("vigencias_sobrepostas", "as linhas se sobrepõem", { linhas: [], ajuste: { encurtar_linha_que_comeca_em: pessoa(banco).cargo[0]!.inicio, ultimo_dia: "2026-05-31" } });
        return perfil("p-01");
      },
    });
    const pessoa = (b: Banco) => b.pessoas.find((p) => p.id === "p-01")!.vinculos[0]!;
    await user.click(await screen.findByRole("button", { name: "Editar linhas de cargos" }));
    const form = await screen.findByRole("form", { name: "Editar linhas de cargos" });
    await user.click(within(form).getByRole("button", { name: "Salvar linhas" }));
    await user.click(await within(form).findByRole("button", { name: /^Encurtar a linha de / }));
    await screen.findByText("Linhas salvas.");
    expect(corpos).toHaveLength(2);
    expect(corpos[1]!.linhas[0]).toMatchObject({ fim: "2026-06-01" });
  });

  it("excluir uma linha pergunta o que fazer com o espaço e manda a lacuna escolhida", async () => {
    const user = userEvent.setup();
    const pedidos: string[] = [];
    abrir("/pessoas/p-01?aba=vinculo", "administrativo", {
      "DELETE /api/v1/vigencias/:tabela/:id": (req) => {
        pedidos.push(new URL(req.url).search);
        return { status: 204 };
      },
    });
    await user.click((await screen.findAllByRole("button", { name: /^Excluir a linha cargos: / }))[0]!);
    const dlg = await screen.findByRole("dialog", { name: "Excluir linha" });
    expect(within(dlg).getByRole("radio", { name: /Deixar vazio/ })).toBeInTheDocument();
    await user.click(within(dlg).getByRole("radio", { name: /Deixar vazio/ }));
    await user.click(within(dlg).getByRole("button", { name: "Excluir linha" }));
    await screen.findByText("Linha excluída.");
    expect(pedidos[0]).toContain("lacuna=buraco");
  });
});
