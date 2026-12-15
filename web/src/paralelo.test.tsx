// Competência em paralelo (F4, fatia 2; D43). Servidor falso com nomes sintéticos (ADR 0016).
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it } from "vitest";
import type { Esquemas } from "@/api/cliente";
import { App, criarApp } from "@/app";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

type Classe = Esquemas["ClasseDiferenca"];
type Papel = "direcao" | "administrativo";

const componente = (nome: Esquemas["Campo"], rotulo: string, planilha: number, zeris: number, sugestao?: string): Esquemas["ComponenteParalelo"] => ({
  componente: nome,
  rotulo,
  unidade: nome === "base" || nome === "resultado" ? "reais" : "quantidade",
  planilha,
  zeris,
  diferenca: zeris - planilha,
  classificacao: null,
  sugestao: sugestao ? { classe: "regra_nova", texto: sugestao } : null,
});

function servidor(papel: Papel = "direcao") {
  const vista: Esquemas["ParaleloVista"] = {
    competencia: "2026-07",
    arquivo: { enviado_em: "2026-08-02T12:00:00.000Z", enviado_por: "Direção Fictícia", nome_arquivo: "sintetica.xlsx" },
    abas: [],
    avisos: [],
    ignorados: [],
    sem_correspondencia: [{ nome: "Alice F.", beneficios: ["va"], motivo: "nenhuma pessoa com este nome", sugestoes: [{ id: "p-1", nome: "Alice Fictícia" }] }],
    linhas: [
      {
        pessoa_id: "p-2",
        nome: "Bruno Exemplo",
        beneficio: "va",
        nome_na_planilha: "Bruno Exemplo",
        regime: null,
        pendente: false,
        iguais: false,
        componentes: [componente("base", "Valor base", 30_000, 32_000, "D37: 12x36 pelos dias reais da escala"), componente("faltas", "Faltas", 100, 100)],
      },
    ],
    resumo: { linhas: 1, iguais: 0, diferencas: 1, classificadas: 0, reconciliada: false },
  };
  const pedidos: unknown[] = [];
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: usuario(papel) }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    "GET /api/v1/pessoas": () => ({ status: 200, corpo: [] }),
    "GET /api/v1/paralelo/2026-07": () => ({ status: 200, corpo: vista }),
    "PUT /api/v1/paralelo/2026-07/casamentos": async (req) => {
      pedidos.push(await req.json());
      return { status: 200, corpo: { ...vista, sem_correspondencia: [] } };
    },
    "PUT /api/v1/paralelo/2026-07/classificacoes": async (req) => {
      const d = (await req.json()) as { itens: Array<{ classe: Classe | null; texto: string | null }> };
      pedidos.push(d);
      const linha = structuredClone(vista.linhas[0]!);
      const i = d.itens[0]!;
      linha.componentes[0]!.classificacao = i.classe ? { classe: i.classe, texto: i.texto ?? "", em: "2026-08-02T12:00:00.000Z", por: "Direção Fictícia" } : null;
      return { status: 200, corpo: { ...vista, linhas: [linha], resumo: { ...vista.resumo, classificadas: i.classe ? 1 : 0, reconciliada: !!i.classe } } };
    },
  });
  return { pedidos };
}

const abrir = () => render(<App app={criarApp(createMemoryHistory({ initialEntries: ["/paralelo?competencia=2026-07"] }))} />);

describe("competência em paralelo", () => {
  beforeEach(() => {
    document.cookie = "zeris-tema=; max-age=0";
  });

  it("casa um nome pela sugestão; aceita a regra sugerida e a competência fica reconciliada", async () => {
    const { pedidos } = servidor();
    abrir();
    const u = userEvent.setup();
    await u.click(await screen.findByRole("button", { name: "Alice F. é Alice Fictícia" }));
    expect(pedidos[0]).toEqual({ nome: "Alice F.", pessoa_id: "p-1" });
    await waitFor(() => expect(screen.queryByRole("region", { name: "Nomes da planilha" })).not.toBeInTheDocument());

    const tabela = screen.getByRole("table", { name: "Diferenças de jul/2026" });
    // Só as diferenças, por padrão; "Tudo" mostra também o que é igual.
    expect(within(tabela).queryByRole("row", { name: /Faltas/ })).not.toBeInTheDocument();
    await u.click(screen.getByRole("radio", { name: "Tudo" }));
    expect(within(tabela).getByRole("row", { name: /Faltas/ })).toBeInTheDocument();

    await u.click(within(screen.getByRole("region", { name: "Sugestões" })).getByRole("button", { name: /Regra nova · D37.*\(1\)/ }));
    expect(pedidos[1]).toEqual({
      itens: [{ pessoa_id: "p-2", beneficio: "va", componente: "base", classe: "regra_nova", texto: "D37: 12x36 pelos dias reais da escala" }],
    });
    expect(await screen.findByText("Reconciliada")).toBeInTheDocument();
  });

  it("classifica a seleção com tipo e porquê obrigatórios", async () => {
    const { pedidos } = servidor();
    abrir();
    const u = userEvent.setup();
    await u.click(await screen.findByRole("checkbox", { name: "Selecionar Valor base do VA de Bruno Exemplo" }));
    await u.click(screen.getByRole("button", { name: "Classificar (1)" }));
    const dlg = await screen.findByRole("dialog", { name: "Classificar" });
    await u.click(within(dlg).getByRole("button", { name: "Salvar" }));
    expect(within(dlg).getByText("Escolha o tipo.")).toBeInTheDocument();
    expect(within(dlg).getByText("Informe o porquê.")).toBeInTheDocument();
    expect(pedidos).toHaveLength(0);
    await u.click(within(dlg).getByRole("button", { name: "Tipo: Escolher" }));
    await u.click(await screen.findByRole("option", { name: "Bug da planilha" }));
    await u.type(within(dlg).getByLabelText("Porquê"), "Fórmula sintética");
    await u.click(within(dlg).getByRole("button", { name: "Salvar" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Classificar" })).not.toBeInTheDocument());
    expect(screen.getByRole("row", { name: /Valor base.*Bug da planilha/ })).toBeInTheDocument();
  });

  it("Administrativo não entra", async () => {
    servidor("administrativo");
    abrir();
    await screen.findByRole("navigation", { name: "Principal" });
    expect(screen.queryByRole("heading", { name: "Competência em paralelo" })).not.toBeInTheDocument();
  });
});
