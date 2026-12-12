// Pessoas — exportar CSV/XLSX das colunas visíveis (F1, fatia 4b). Colunas sensíveis desmarcadas, com cadeado. Só dados fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { nomeDoArquivo } from "@/api/exportacao";
import { criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-07";
/** O roteador guarda listas na URL em JSON. */
const lista = (v: string[]) => encodeURIComponent(JSON.stringify(v));

function abrir(caminho: string, papel: "direcao" | "administrativo" | "consulta" = "administrativo") {
  const rotas = rotasPessoas(criarBanco(HOJE), { papel });
  const pedidos: URL[] = [];
  const exportar = rotas["GET /api/v1/pessoas/exportar"]!;
  rotas["GET /api/v1/pessoas/exportar"] = (req, p) => {
    pedidos.push(new URL(req.url));
    return exportar(req, p);
  };
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario(papel), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...rotas,
  });
  render(<App app={criarApp(createMemoryHistory({ initialEntries: [caminho] }))} />);
  return { pedidos };
}

const tabela = async () => {
  const t = await screen.findByRole("table", { name: "Pessoas" });
  await waitFor(() => expect(t).not.toHaveAttribute("aria-busy"));
  return t;
};

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
  vi.stubGlobal("URL", Object.assign(URL, { createObjectURL: vi.fn(() => "blob:falso"), revokeObjectURL: vi.fn() }));
});
afterEach(() => vi.useRealTimers());

describe("exportar a lista", () => {
  it("as colunas visíveis vêm marcadas, as sensíveis desmarcadas com cadeado; baixa com os filtros da tela", async () => {
    const user = userEvent.setup();
    const { pedidos } = abrir(`/pessoas?visao=todos&colunas=${lista(["matricula", "cargo", "cpf"])}&vinculo=${lista(["clt"])}`);
    await tabela();
    await user.click(screen.getByRole("button", { name: "Exportar" }));
    const dlg = await screen.findByRole("dialog", { name: "Exportar lista" });
    expect(within(dlg).getByRole("switch", { name: "Matrícula" })).toHaveAttribute("aria-checked", "true");
    expect(within(dlg).getByRole("switch", { name: "Cargo" })).toHaveAttribute("aria-checked", "true");
    expect(within(dlg).getByRole("switch", { name: "CPF (dado pessoal)" })).toHaveAttribute("aria-checked", "false");
    expect(within(dlg).getByText("Dado pessoal: o acesso fica registrado.")).toBeInTheDocument();

    await user.click(within(dlg).getByRole("button", { name: /Baixar XLSX/ }));
    await screen.findByText(/^Lista exportada: pessoas\.xlsx\.$/);
    const q = pedidos.at(-1)!.searchParams;
    expect(q.get("formato")).toBe("xlsx");
    expect(q.getAll("coluna")).toEqual(["matricula", "nome", "cargo"]);
    expect(q.get("sensiveis")).toBeNull();
    expect(q.get("visao")).toBe("todos");
    expect(q.getAll("vinculo")).toEqual(["clt"]);
    expect(URL.createObjectURL).toHaveBeenCalled();
  });

  it("marcar o CPF avisa que o acesso fica registrado e manda sensiveis=true", async () => {
    const user = userEvent.setup();
    const { pedidos } = abrir(`/pessoas?colunas=${lista(["cpf"])}`);
    await tabela();
    await user.click(screen.getByRole("button", { name: "Exportar" }));
    const dlg = await screen.findByRole("dialog", { name: "Exportar lista" });
    await user.click(within(dlg).getByRole("radio", { name: "CSV" }));
    await user.click(within(dlg).getByRole("switch", { name: "CPF (dado pessoal)" }));
    expect(within(dlg).getByText(/CPF é dado pessoal: o acesso fica registrado/)).toBeInTheDocument();
    await user.click(within(dlg).getByRole("button", { name: /Baixar CSV/ }));
    await screen.findByText(/^Lista exportada:/);
    const q = pedidos.at(-1)!.searchParams;
    expect(q.getAll("coluna")).toEqual(["nome", "cpf"]);
    expect(q.get("sensiveis")).toBe("true");
    expect(q.get("formato")).toBe("csv");
  });

  it("Consulta pedindo dado pessoal: a recusa do servidor aparece no diálogo", async () => {
    const user = userEvent.setup();
    abrir(`/pessoas?colunas=${lista(["cpf"])}`, "consulta");
    await tabela();
    await user.click(screen.getByRole("button", { name: "Exportar" }));
    const dlg = await screen.findByRole("dialog", { name: "Exportar lista" });
    await user.click(within(dlg).getByRole("switch", { name: "CPF (dado pessoal)" }));
    await user.click(within(dlg).getByRole("button", { name: /Baixar/ }));
    expect(await within(dlg).findByText("sem permissão para dados pessoais")).toBeInTheDocument();
  });

  it("nome do arquivo vem do Content-Disposition", () => {
    expect(nomeDoArquivo(`attachment; filename="pessoas-2026-12-07.csv"; filename*=UTF-8''pessoas%20dez.csv`, "csv")).toBe("pessoas dez.csv");
    expect(nomeDoArquivo('attachment; filename="pessoas-2026-12-07.xlsx"', "xlsx")).toBe("pessoas-2026-12-07.xlsx");
    expect(nomeDoArquivo(null, "csv")).toBe("pessoas.csv");
  });
});
