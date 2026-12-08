// Tela "Agora" (F1, fatia 2): plantão em curso com a líder no topo, Ligar e WhatsApp, "A seguir", "Amanhã" e outra data.
// Só dados fictícios. Na base falsa, PL1D/PL1N trabalham nos dias pares desde a âncora (08/12/2026) e PL2D/PL2N nos
// ímpares (07/12/2026); o PL2N não tem líder.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { instanteLocal, linkTelefone, numeroWhatsapp } from "@/api/escala";
import { type Banco, criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

function abrir(caminho: string, relogio: string, papel: "direcao" | "administrativo" | "consulta" = "direcao") {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(relogio));
  const banco: Banco = criarBanco("2026-12-07");
  const pedidos: string[] = [];
  const rotas = rotasPessoas(banco, { papel });
  servidorFalso({
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => ({ status: 200, corpo: { ...usuario(papel), foto: null } }),
    "GET /api/v1/sistema/protecao": () => ({ status: 200, corpo: { situacao: "em_dia", protegido_ate: null } }),
    ...Object.fromEntries(
      Object.entries(rotas).map(([chave, f]) => [
        chave,
        (req: Request, params: Record<string, string>) => {
          const u = new URL(req.url);
          pedidos.push(`${req.method} ${u.pathname}${u.search}`);
          return f(req, params);
        },
      ]),
    ),
  });
  const app = criarApp(createMemoryHistory({ initialEntries: [caminho] }));
  render(<App app={app} />);
  return { app, banco, pedidos };
}

afterEach(() => vi.useRealTimers());

const plantao = (codigo: RegExp) => screen.findByRole("region", { name: codigo });

describe("Agora", () => {
  it("às 02:00 mostra o noturno que começou na véspera, sem líder, e o diurno das 07:00 a seguir", async () => {
    const { pedidos } = abrir("/agora", "2026-12-08T02:00:00-03:00");
    expect(await screen.findByRole("heading", { level: 1, name: "Agora" })).toBeInTheDocument();
    expect(screen.getByText("Terça-feira, 8 de dezembro · 02:00", { exact: false })).toBeInTheDocument();
    // O instante vai do relógio do aparelho, no fuso da casa.
    expect(pedidos).toContain("GET /api/v1/agora?em=2026-12-08T02%3A00");

    const emCurso = await screen.findByRole("region", { name: "Em plantão agora" });
    const noturno = await within(emCurso).findByRole("region", { name: /PL2N/ });
    expect(within(noturno).getByText("Começou ontem às 19:00 · termina hoje às 07:00")).toBeInTheDocument();
    expect(within(noturno).getByText("Equipe sem líder cadastrada.")).toBeInTheDocument();

    const aSeguir = screen.getByRole("region", { name: "A seguir" });
    const diurno = within(aSeguir).getByRole("region", { name: /PL1D/ });
    expect(within(diurno).getByText("Começa hoje às 07:00 · termina hoje às 19:00")).toBeInTheDocument();
    expect(within(diurno).getByText("Líder")).toBeInTheDocument();
    expect(within(diurno).getByRole("link", { name: "Alice Fictícia" })).toBeInTheDocument();
  });

  it("líder no topo com Ligar (tel:) e WhatsApp (wa.me): um toque até o discador", async () => {
    const { banco } = abrir("/agora", "2026-12-08T10:00:00-03:00");
    const card = await plantao(/PL1D/);
    const alice = banco.pessoas.find((p) => p.id === "p-01")!;
    const ligar = within(card).getByRole("link", { name: "Ligar para Alice Fictícia" });
    expect(ligar).toHaveAttribute("href", linkTelefone(alice.telefone!));
    expect(ligar.getAttribute("href")).toMatch(/^tel:\d{10,11}$/);
    const zap = within(card).getByRole("link", { name: "WhatsApp de Alice Fictícia" });
    expect(zap).toHaveAttribute("href", `https://wa.me/${numeroWhatsapp(alice.telefone!)}`);
    expect(zap).toHaveAttribute("target", "_blank");
    // A líder vem antes de todos os membros, e não se repete entre eles.
    const links = within(card).getAllByRole("link", { name: /^Ligar para / });
    expect(links[0]).toBe(ligar);
    expect(within(within(card).getByRole("list", { name: "Equipe PL1D" })).queryByText("Alice Fictícia")).not.toBeInTheDocument();
  });

  it("Amanhã e Escolher data mostram a escala do dia, com o calendário próprio", async () => {
    const { pedidos } = abrir("/agora", "2026-12-08T10:00:00-03:00");
    const u = userEvent.setup();
    await plantao(/PL1D/);
    await u.click(screen.getByRole("button", { name: "Amanhã" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Amanhã" })).toBeInTheDocument();
    expect(pedidos).toContain("GET /api/v1/escala/2026-12-09");
    // Dia 09: ímpar desde a âncora do PL1D, então trabalham PL2D e PL2N.
    expect(await plantao(/PL2D/)).toBeInTheDocument();
    expect(screen.getByRole("region", { name: /PL2N/ })).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: /PL1D/ })).not.toBeInTheDocument();

    await u.click(screen.getByRole("button", { name: "Escolher data" }));
    const cal = await screen.findByRole("dialog", { name: "Escolher data" });
    await u.click(within(cal).getByRole("gridcell", { name: "25/12/2026" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Escala do dia" })).toBeInTheDocument();
    expect(pedidos).toContain("GET /api/v1/escala/2026-12-25");
    expect(await screen.findByText("Sem expediente neste dia.")).toBeInTheDocument();
    expect(screen.getByText("Feriado: Feriado de exemplo")).toBeInTheDocument();

    await u.click(screen.getByRole("button", { name: "Agora" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Agora" })).toBeInTheDocument();
  });

  it("aparece no menu e o expediente 5x2 do dia útil lista quem está de expediente", async () => {
    abrir("/agora", "2026-12-08T10:00:00-03:00", "consulta");
    expect(await screen.findByRole("link", { name: "Agora" })).toHaveAttribute("aria-current", "page");
    const exp = await screen.findByRole("region", { name: "Expediente de hoje" });
    expect(within(exp).getAllByRole("listitem").length).toBeGreaterThan(0);
  });
});

describe("abertura no celular", () => {
  const celular = () =>
    vi.stubGlobal("matchMedia", (q: string) => ({ matches: q.includes("max-width"), media: q, addEventListener() {}, removeEventListener() {} }));

  it("a Direção abre o app no Agora; o Início continua a um toque", async () => {
    celular();
    const { app } = abrir("/", "2026-12-08T10:00:00-03:00", "direcao");
    expect(await screen.findByRole("heading", { level: 1, name: "Agora" })).toBeInTheDocument();
    expect(app.router.state.location.pathname).toBe("/agora");
    await userEvent.setup().click(screen.getByRole("link", { name: "Início" }));
    expect(await screen.findByRole("heading", { level: 1, name: "Início" })).toBeInTheDocument();
  });

  it("os outros papéis continuam abrindo no Início", async () => {
    celular();
    abrir("/", "2026-12-08T10:00:00-03:00", "administrativo");
    expect(await screen.findByRole("heading", { level: 1, name: "Início" })).toBeInTheDocument();
  });
});

describe("instante local", () => {
  it("usa o fuso da casa, não o do aparelho", () => {
    expect(instanteLocal(new Date("2026-12-08T05:00:00Z"))).toBe("2026-12-08T02:00");
    expect(instanteLocal(new Date("2026-12-08T02:59:00Z"))).toBe("2026-12-07T23:59");
  });
  it("monta tel: e wa.me só com dígitos, com o 55 quando falta", () => {
    const n = ["(", "6", "7", ") ", "9", "1234", "-", "5678"].join("");
    expect(linkTelefone(n)).toBe(`tel:${["67", "9", "1234", "5678"].join("")}`);
    expect(numeroWhatsapp(n)).toBe(["55", "67", "9", "1234", "5678"].join(""));
    expect(numeroWhatsapp("123")).toBeNull();
  });
});
