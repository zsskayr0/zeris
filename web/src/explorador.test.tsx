// Documentos como explorador: pastas Home › Departamento › Equipe › Funcionário, soltos na Home, busca nas subpastas,
// painel no clique, janela no duplo clique e menu no botão direito. Só dados fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { App, criarApp } from "@/app";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const ok = (corpo: unknown) => () => ({ status: 200, corpo });
const doc = (id: string, titulo: string, pessoa: { id: string; nome: string } | null, estado = "ativo") => ({
  id,
  titulo,
  categoria_id: "c-1",
  categoria_nome: "Contrato",
  classe_sensibilidade: "geral",
  pessoa_id: pessoa?.id ?? null,
  pessoa_nome: pessoa?.nome ?? null,
  criado_em: "2026-12-01T12:00:00.000Z",
  duplicata_de: [],
  duplicata_mantida: false,
  estado,
  grupo_origem: "Enviados",
  origem: "upload",
  ligacoes: [],
  paginas: [],
  pdf_derivado: "nao_se_aplica",
  selo_backup: { protegido: false, protegido_em: null, texto: "" },
  vencido: false,
  versao: 1,
  versoes: [{ n: 1, mime: "image/heic", nome_original: titulo, derivado: false }],
});
const ALICE = { id: "p-1", nome: "Alice Fictícia" };
const BRUNO = { id: "p-2", nome: "Bruno Exemplo" };
const pessoa = (p: typeof ALICE, departamento: { id: string; nome: string } | null, equipe: { id: string; codigo: string } | null) => ({ ...p, departamento, equipe, agendadas: [], a_confirmar: [] });

function abrir(preferencias: Record<string, unknown> = {}) {
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario("administrativo"), foto: null, preferencias } }),
    "GET /api/v1/sistema/protecao": ok({ situacao: "em_dia", protegido_ate: null }),
    "GET /api/v1/categorias": ok([{ id: "c-1", nome: "Contrato", classe_sensibilidade: "geral", ativa: true, ordem: 1 }]),
    "GET /api/v1/pessoas": ok([pessoa(ALICE, { id: "d-1", nome: "Cuidado" }, { id: "e-1", codigo: "A" }), pessoa(BRUNO, null, null)]),
    "GET /api/v1/documentos": ok({ total: 2, itens: [doc("a-1", "Contrato da Alice", ALICE), doc("a-2", "Contrato do Bruno", BRUNO)] }),
    "GET /api/v1/documentos/a-classificar": ok({ total: 1, grupos: [], itens: [doc("f-1", "Foto solta", null, "a_classificar")] }),
  });
  const app = criarApp(createMemoryHistory({ initialEntries: ["/documentos"] }));
  render(<App app={app} />);
  return app;
}

const arquivos = async () => within(await screen.findByRole("table", { name: "Arquivos" }));
const item = async (nome: string) => (await arquivos()).findByRole("button", { name: new RegExp(`^${nome}`) });

describe("explorador de documentos", () => {
  it("a Home tem os departamentos, o Sem departamento e os soltos; as pastas descem até o funcionário e Backspace sobe", async () => {
    const user = userEvent.setup();
    abrir();
    await item("Foto solta");
    expect((await arquivos()).getAllByRole("row").slice(1).map((r) => r.querySelector("[data-item]")?.textContent)).toEqual(["Cuidado", "Sem departamento", "Foto soltaa classificar"]);

    await user.dblClick(await item("Cuidado"));
    await user.dblClick(await item("Equipe A"));
    await user.dblClick(await item("Alice Fictícia"));
    await item("Contrato da Alice");
    const caminho = screen.getByRole("navigation", { name: "Caminho" });
    expect(within(caminho).getAllByRole("button").map((b) => b.textContent)).toEqual(["Home", "Cuidado", "Equipe A", "Alice Fictícia"]);
    (await item("Contrato da Alice")).focus();
    await user.keyboard("{Backspace}");
    await item("Alice Fictícia");

    await user.click(within(caminho).getByRole("button", { name: "Home" }));
    await user.dblClick(await item("Sem departamento"));
    await item("Sem equipe");
  });

  it("com o painel desligado nas preferências, o clique só seleciona", async () => {
    const user = userEvent.setup();
    abrir({ documentos_painel: false });
    // Espera a preferência chegar do servidor.
    await waitFor(() => expect(document.cookie).toContain("p=0"));
    await user.click(await item("Foto solta"));
    expect((await item("Foto solta")).closest("tr")).toHaveAttribute("aria-selected", "true");
    expect(screen.queryByRole("complementary", { name: "Painel do documento" })).not.toBeInTheDocument();
  });

  it("a busca acha nas subpastas", async () => {
    const user = userEvent.setup();
    abrir();
    await item("Foto solta");
    await user.type(screen.getByRole("searchbox", { name: "Buscar documento" }), "a");
    await item("Contrato do Bruno");
    await item("Contrato da Alice");
  });

  it("clique abre o painel, duplo clique a janela e botão direito o menu", async () => {
    const user = userEvent.setup();
    const app = abrir();
    await user.click(await item("Foto solta"));
    const painel = await screen.findByRole("complementary", { name: "Painel do documento" });
    expect(within(painel).getByRole("link", { name: "Classificar" })).toBeInTheDocument();

    await user.dblClick(await item("Foto solta"));
    const janela = await screen.findByRole("dialog", { name: "Foto solta" });
    await user.click(within(janela).getByRole("button", { name: "Fechar" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Foto solta" })).not.toBeInTheDocument());
    expect((app.router.state.location.search as { doc?: string }).doc).toBeUndefined();

    await user.pointer({ keys: "[MouseRight]", target: await item("Foto solta") });
    const menu = await screen.findByRole("menu", { name: "Ações de Foto solta" });
    expect(within(menu).getAllByRole("menuitem").map((i) => i.textContent)).toEqual(["Abrir", "Ver no painel", "Baixar", "Classificar"]);
  });
});
