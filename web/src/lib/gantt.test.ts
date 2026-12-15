import { describe, expect, it } from "vitest";
import { barra, diaN, janela, meses, ordenar, type PessoaFaixas } from "@/lib/gantt";

const P = (nome: string, admissao: string | null, departamento: string | null, faixas: PessoaFaixas["faixas"] = []): PessoaFaixas => ({
  pessoa: { id: nome, nome, matricula: 1 },
  admissao,
  departamento,
  faixas,
});

describe("gantt", () => {
  it("barra: fim é o último dia (inclusive); aberta vai até hoje; sem início começa na borda", () => {
    const ini = diaN("2026-01-01");
    const b = barra({ tipo: "cargo", valor: "X", vinculo_id: "v", inicio: "2026-01-11", fim: "2026-01-20" }, ini, 2, "2026-12-01");
    expect(b).toMatchObject({ x: 20, largura: 20, aberta: false });
    const a = barra({ tipo: "afastamento", valor: "A", vinculo_id: "v", inicio: "2026-11-30", fim: null }, ini, 1, "2026-12-01");
    expect(a.aberta).toBe(true);
    expect(a.largura).toBe(2);
    expect(barra({ tipo: "vinculo", valor: "CLT", vinculo_id: "v", inicio: null, fim: "2026-01-02" }, ini, 1, "2026-12-01")).toMatchObject({ x: 0, largura: 2, semInicio: true });
  });

  it("janela começa no 1º dia do mês do primeiro início e vai até depois de hoje", () => {
    const j = janela([P("A", null, null, [{ tipo: "vinculo", valor: "CLT", vinculo_id: "v", inicio: "2025-03-17", fim: null }])], "2026-12-01");
    expect(j.ini).toBe(diaN("2025-03-01"));
    expect(j.fim).toBeGreaterThan(diaN("2026-12-01"));
    expect(meses(j.ini, j.fim)[0]).toMatchObject({ mes: 2, ano: 2025, dias: 31 });
  });

  it("ordena por nome, admissão (sem admissão por último) e departamento", () => {
    const l = [P("Bia", "2022-01-01", "Cozinha"), P("Ana", "2024-01-01", "Enfermagem"), P("Caio", null, null)];
    expect(ordenar(l, "nome").map((p) => p.pessoa.nome)).toEqual(["Ana", "Bia", "Caio"]);
    expect(ordenar(l, "admissao").map((p) => p.pessoa.nome)).toEqual(["Bia", "Ana", "Caio"]);
    expect(ordenar(l, "departamento").map((p) => p.pessoa.nome)).toEqual(["Bia", "Ana", "Caio"]);
  });
});
