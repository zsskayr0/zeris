// Linha do tempo: a aba Histórico da ficha (Registro | Linha do tempo) e a tela de todos. Só dados fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const evento = (id: string, data: string, tipo: string, texto: string, nome = "Alice Fictícia", extra = {}) => ({
  id, data, tipo, texto, futuro: false, vinculo_id: "v-1", pessoa: { id: "p-01", nome, matricula: 7 }, ...extra,
});
const EVENTOS = [
  evento("e3", "2026-03-10", "cargo", "Cargo mudou", "Alice Fictícia", { antes: "Cuidador Supervisor", depois: "Diretor Administrativo" }),
  evento("e2", "2025-06-01", "ferias_inicio", "Início das férias"),
  evento("e1", "2024-01-15", "admissao", "Admissão"),
];

const FAIXAS = [
  {
    pessoa: { id: "p-01", nome: "Alice Fictícia", matricula: 7 },
    admissao: "2024-01-15",
    desligamento: null,
    departamento: "Enfermagem",
    faixas: [
      { tipo: "vinculo", valor: "CLT", vinculo_id: "v-1", inicio: "2024-01-15", fim: null },
      { tipo: "cargo", valor: "Cuidador Supervisor", vinculo_id: "v-1", inicio: "2024-01-15", fim: "2026-03-09" },
      { tipo: "cargo", valor: "Diretor Administrativo", vinculo_id: "v-1", inicio: "2026-03-10", fim: null },
      { tipo: "afastamento", valor: "Afastamento por doença", vinculo_id: "v-1", inicio: "2026-11-01", fim: null },
    ],
  },
];

function abrir(caminho: string) {
  const consultas: string[] = [];
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario("administrativo"), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...rotasPessoas(criarBanco("2026-12-07"), { papel: "administrativo" }),
    "GET /api/v1/linha-do-tempo/faixas": (req) => {
      consultas.push(`faixas${new URL(req.url).search}`);
      return { status: 200, corpo: { pessoas: FAIXAS } };
    },
    "GET /api/v1/linha-do-tempo": (req) => {
      consultas.push(new URL(req.url).search);
      return { status: 200, corpo: { itens: EVENTOS, total: EVENTOS.length, pagina: 1, por_pagina: 50 } };
    },
  });
  const app = criarApp(createMemoryHistory({ initialEntries: [caminho] }));
  render(<App app={app} />);
  return { app, consultas };
}

afterEach(() => vi.unstubAllGlobals());

describe("linha do tempo", () => {
  it("aba Histórico alterna para a linha do tempo da pessoa, agrupada por ano", async () => {
    const user = userEvent.setup();
    const { consultas } = abrir("/pessoas/p-01?aba=historico");
    await user.click(await screen.findByRole("radio", { name: "Linha do tempo" }));
    await user.click(await screen.findByRole("radio", { name: "Lista" }));
    const l2026 = await screen.findByRole("region", { name: "2026" });
    expect(within(l2026).getByText("Cuidador Supervisor → Diretor Administrativo")).toBeInTheDocument();
    expect(screen.getByRole("region", { name: "2025" })).toBeInTheDocument();
    expect(screen.getByRole("region", { name: "2024" })).toHaveTextContent("Admissão");
    expect(consultas[0]).toContain("pessoa=p-01");
  });

  it("a tela de todos mostra nome, matrícula e link para a ficha, e filtra por período e tipo", async () => {
    const user = userEvent.setup();
    const { app, consultas } = abrir("/linha-do-tempo?vista=lista");
    const link = (await screen.findAllByRole("link", { name: /Alice Fictícia/ }))[0]!;
    expect(link).toHaveTextContent("#7");
    expect(link).toHaveAttribute("href", "/pessoas/p-01");
    await user.click(screen.getByRole("radio", { name: "30 dias" }));
    await waitFor(() => expect(app.router.state.location.search).toMatchObject({ periodo: "30" }));
    await waitFor(() => expect(consultas.at(-1)).toMatch(/de=\d{4}-\d{2}-\d{2}/));
  });

  it("o gráfico é o padrão: faixas por pessoa, afastamento sem volta, zoom e ordem", async () => {
    const user = userEvent.setup();
    const { app, consultas } = abrir("/linha-do-tempo");
    const grafico = await screen.findByRole("group", { name: "Linha do tempo em gráfico" });
    expect(consultas.some((c) => c.startsWith("faixas") && c.includes("tipos=vinculo%2Ccargo%2Cescala%2Cferias%2Cafastamento"))).toBe(true);
    expect(within(grafico).getByRole("link", { name: /Alice Fictícia/ })).toHaveAttribute("href", "/pessoas/p-01");
    expect(within(grafico).getByRole("img", { name: /Afastamento · Afastamento por doença — 01\/11\/26, sem volta/ })).toBeInTheDocument();
    expect(within(grafico).getByRole("img", { name: /Cargo · Cuidador Supervisor — 15\/01\/24 a 09\/03\/26/ })).toBeInTheDocument();
    expect(within(grafico).getByRole("img", { name: /Cargo · Diretor Administrativo — 10\/03\/26, até hoje/ })).toBeInTheDocument();
    expect(screen.getByRole("list", { name: "Legenda" })).toHaveTextContent("Afastamento sem volta");
    await user.click(screen.getByRole("button", { name: "Aproximar" }));
    expect(screen.getByText("Trimestre")).toBeInTheDocument();
    await user.click(screen.getByRole("radio", { name: "Lista" }));
    await waitFor(() => expect(app.router.state.location.search).toMatchObject({ vista: "lista" }));
  });
});
