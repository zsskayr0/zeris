// Perfil › Vínculo e contrato › adicionais (F1, fatia 2): classe B por tipo, com vigência e histórico. Só registro; o
// cálculo fica para a F3. Só dados fictícios.
import { createMemoryHistory } from "@tanstack/react-router";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { App, criarApp } from "@/app";
import { type Banco, criarBanco, rotasPessoas } from "@/teste/pessoas-ficticias";
import { pronto, servidorFalso, usuario } from "@/teste/servidor";

const HOJE = "2026-12-07";

function abrir(id: string, papel: "direcao" | "administrativo" | "consulta" = "administrativo") {
  const banco: Banco = criarBanco(HOJE);
  const corpos: Array<{ chave: string; corpo: unknown }> = [];
  const rotas = Object.fromEntries(
    Object.entries(rotasPessoas(banco, { papel })).map(([chave, f]) => [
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
    ...rotas,
  });
  render(<App app={criarApp(createMemoryHistory({ initialEntries: [`/pessoas/${id}?aba=vinculo`] }))} />);
  return { banco, corpos };
}

/** O primeiro vínculo CLT de alguém com e de alguém sem insalubridade no banco fictício. */
function comESem(b: Banco) {
  const insal = (p: Banco["pessoas"][number]) => p.vinculos.some((v) => v.ficha!.adicionais.some((a) => a.tipo === "insalubridade"));
  const clt = b.pessoas.filter((p) => p.vinculos.some((v) => v.tipo === "clt" && v.encerramento == null));
  return { com: clt.find(insal)!, sem: clt.find((p) => !insal(p))! };
}

const adicionaisDe = (b: Banco, id: string) => b.pessoas.find((p) => p.id === id)!.vinculos[0]!.ficha!.adicionais;

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(`${HOJE}T12:00:00-03:00`));
});
afterEach(() => vi.useRealTimers());

describe("adicionais", () => {
  it("uma linha por tipo, com o vigente e desde quando; o histórico na trilha; o aviso de que o cálculo é da F3", async () => {
    const { com } = comESem(criarBanco(HOJE));
    abrir(com.id);
    expect(await screen.findByText("Sim · Grau médio")).toBeInTheDocument();
    for (const r of ["Insalubridade", "Quinquênio", "Salário-família", "Elegível a adiantamento"]) expect(screen.getAllByText(r).length).toBeGreaterThan(0);
    expect(screen.getByText("Adicionais: só o registro. O cálculo entra no fechamento (F3).")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Adicionais" })).toBeInTheDocument();
    expect(screen.getByText("Insalubridade: Sim · Grau médio")).toBeInTheDocument();
  });

  it("mudança com Tem cria a linha a partir da data, com chave de idempotência", async () => {
    const user = userEvent.setup();
    const { sem } = comESem(criarBanco(HOJE));
    const { banco, corpos } = abrir(sem.id);
    await user.click(await screen.findByRole("button", { name: "Mudar insalubridade" }));
    const balao = await screen.findByRole("dialog", { name: "Mudar insalubridade" });
    expect(within(balao).getByRole("radio", { name: "Tem" })).toBeChecked();
    await user.type(within(balao).getByRole("textbox", { name: "Detalhe (opcional)" }), "Grau máximo");
    const data = within(balao).getByRole("textbox", { name: "A partir de" });
    await user.tripleClick(data);
    await user.keyboard("01/12/2026");
    await user.tab();
    await user.click(within(balao).getByRole("button", { name: /Salvar/ }));
    expect(await screen.findByText("Insalubridade a partir de 01/12/2026.")).toBeInTheDocument();
    expect(corpos.at(-1)).toEqual({
      chave: `POST /api/v1/vinculos/${sem.vinculos[0]!.id}/adicionais`,
      corpo: { tipo: "insalubridade", parametros: "Grau máximo", observacao: null, inicio: "2026-12-01" },
    });
    expect(adicionaisDe(banco, sem.id).find((a) => a.tipo === "insalubridade")).toMatchObject({ parametros: "Grau máximo", inicio: "2026-12-01", fim: null });
    expect(await screen.findByText("Sim · Grau máximo")).toBeInTheDocument();
  });

  it("mudança com Não tem encerra a vigente; data futura fica agendada, com chip", async () => {
    const user = userEvent.setup();
    const { com } = comESem(criarBanco(HOJE));
    const { banco, corpos } = abrir(com.id);
    await user.click(await screen.findByRole("button", { name: "Mudar insalubridade" }));
    const balao = await screen.findByRole("dialog", { name: "Mudar insalubridade" });
    // Abre em "Tem" com o registrado; Enter + Enter sem mudar nada não grava.
    expect(within(balao).getByRole("radio", { name: "Tem" })).toBeChecked();
    expect(within(balao).getByRole("textbox", { name: "Detalhe (opcional)" })).toHaveValue("Grau médio");
    await user.click(within(balao).getByRole("button", { name: /Salvar/ }));
    expect(await within(balao).findByText(/Nada mudou/)).toBeInTheDocument();
    await user.click(within(balao).getByRole("radio", { name: "Não tem" }));
    await user.click(within(balao).getByRole("button", { name: "1º do próximo mês" }));
    expect(within(balao).getByText("Fica agendada: até lá, vale o atual.")).toBeInTheDocument();
    await user.click(within(balao).getByRole("button", { name: /Salvar/ }));
    expect(await screen.findByText("Insalubridade encerrado: o último dia foi 31/12/2026.")).toBeInTheDocument();
    expect(corpos.at(-1)?.chave).toMatch(/^PATCH \/api\/v1\/adicionais\//);
    expect(corpos.at(-1)?.corpo).toMatchObject({ tipo: "insalubridade", fim: "2027-01-01", versao: 1 });
    expect(adicionaisDe(banco, com.id).find((a) => a.tipo === "insalubridade")?.fim).toBe("2027-01-01");
    expect(await screen.findByText(/Mudança agendada:/)).toBeInTheDocument();
  });

  it("correção troca o detalhe no lugar, sem nova vigência", async () => {
    const user = userEvent.setup();
    const { com } = comESem(criarBanco(HOJE));
    const { banco, corpos } = abrir(com.id);
    await user.click(await screen.findByRole("button", { name: "Mudar insalubridade" }));
    const balao = await screen.findByRole("dialog", { name: "Mudar insalubridade" });
    await user.click(within(balao).getByRole("radio", { name: "É uma correção" }));
    expect(within(balao).getByRole("radio", { name: "Tem" })).toBeChecked();
    const detalhe = within(balao).getByRole("textbox", { name: "Detalhe (opcional)" });
    expect(detalhe).toHaveValue("Grau médio");
    await user.clear(detalhe);
    await user.type(detalhe, "Grau mínimo{Enter}");
    expect(await screen.findByText("Insalubridade corrigido.")).toBeInTheDocument();
    expect(corpos.at(-1)?.corpo).toMatchObject({ tipo: "insalubridade", parametros: "Grau mínimo", versao: 1 });
    const linhas = adicionaisDe(banco, com.id).filter((a) => a.tipo === "insalubridade");
    expect(linhas).toHaveLength(1);
    expect(linhas[0]).toMatchObject({ parametros: "Grau mínimo", fim: null });
  });

  it("sobreposição recusada (409) aparece no balão", async () => {
    const user = userEvent.setup();
    const { com } = comESem(criarBanco(HOJE));
    abrir(com.id);
    await user.click(await screen.findByRole("button", { name: "Mudar insalubridade" }));
    const balao = await screen.findByRole("dialog", { name: "Mudar insalubridade" });
    await user.clear(within(balao).getByRole("textbox", { name: "Detalhe (opcional)" }));
    // Antes do início da linha vigente: o servidor recusa.
    const data = within(balao).getByRole("textbox", { name: "A partir de" });
    await user.tripleClick(data);
    await user.keyboard("01/01/2000");
    await user.tab();
    await user.click(within(balao).getByRole("button", { name: /Salvar/ }));
    expect(await within(balao).findByText(/Já há este adicional nesse período/)).toBeInTheDocument();
  });

  it("Consulta não vê os adicionais", async () => {
    const { com } = comESem(criarBanco(HOJE));
    abrir(com.id, "consulta");
    expect(await screen.findByRole("heading", { name: /vínculo/ })).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByText("Insalubridade")).not.toBeInTheDocument());
    expect(screen.queryByRole("button", { name: "Mudar insalubridade" })).not.toBeInTheDocument();
  });
});
