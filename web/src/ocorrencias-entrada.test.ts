// Linha de entrada da grade de ocorrências: datas curtas, "até", resumo dos plantões e impacto. Funções puras.
import { describe, expect, it } from "vitest";
import type { Impacto } from "@/api/ocorrencias";
import { formatarPercentual, lerAte, lerDataLinha, lerPercentual, resumoDias, rotuloCompetencia, somarCompetencia, textoImpacto } from "@/telas/ocorrencias/entrada";

const ctx = { competencia: "2026-11", anterior: "2026-11-12", hoje: "2026-12-07" };
const plantao = (data: string) => ({ data, competencia: data.slice(0, 7), origem: "escala" as const, tipo: "plantao" as const });

describe("data da linha", () => {
  it("aceita 12 (dia da competência), 12/11, ontem, +1 e -2", () => {
    expect(lerDataLinha("12", ctx)).toBe("2026-11-12");
    expect(lerDataLinha("3", ctx)).toBe("2026-11-03");
    expect(lerDataLinha("12/11", ctx)).toBe("2026-11-12");
    expect(lerDataLinha("30/12/2026", ctx)).toBe("2026-12-30");
    expect(lerDataLinha("ontem", ctx)).toBe("2026-12-06");
    expect(lerDataLinha("+1", ctx)).toBe("2026-11-13");
    expect(lerDataLinha("-2", ctx)).toBe("2026-11-10");
    expect(lerDataLinha("+1", { ...ctx, anterior: null })).toBe("2026-12-08");
  });
  it("dd/mm usa o ano da competência, mesmo lançando em janeiro", () => {
    expect(lerDataLinha("28/12", { competencia: "2026-12", anterior: null, hoje: "2027-01-05" })).toBe("2026-12-28");
  });
  it("recusa o que não é data", () => {
    expect(lerDataLinha("31", ctx)).toBeNull();
    expect(lerDataLinha("abc", ctx)).toBeNull();
    expect(lerDataLinha("", ctx)).toBeNull();
  });
});

describe("até", () => {
  it("vazio é o mesmo dia; dia antes do início vira o mês seguinte; +2 conta do início", () => {
    expect(lerAte("", "2026-11-28")).toBe("mesmo_dia");
    expect(lerAte("30", "2026-11-28")).toBe("2026-11-30");
    expect(lerAte("2", "2026-11-28")).toBe("2026-12-02");
    expect(lerAte("03/12", "2026-11-28")).toBe("2026-12-03");
    expect(lerAte("+2", "2026-11-28")).toBe("2026-11-30");
    expect(lerAte("20/11", "2026-11-28")).toBeNull();
  });
});

describe("resumo e impacto (sem valores)", () => {
  it("3 plantões no mesmo mês", () => {
    const i: Impacto = { dias: ["2026-11-12", "2026-11-14", "2026-11-16"].map(plantao), por_competencia: [{ competencia: "2026-11", n: 3 }], resumo: "", sem_escala: false };
    expect(resumoDias(i)).toBe("3 plantões: 12, 14, 16/11");
    expect(textoImpacto(i)).toBe("afeta nov/2026 · 3 plantões");
  });
  it("atestado cruzando a virada do mês divide por competência", () => {
    const i: Impacto = {
      dias: ["2026-11-28", "2026-11-30", "2026-12-02"].map(plantao),
      por_competencia: [
        { competencia: "2026-11", n: 2 },
        { competencia: "2026-12", n: 1 },
      ],
      resumo: "",
      sem_escala: false,
    };
    expect(resumoDias(i)).toBe("3 plantões: 28, 30/11, 02/12");
    expect(textoImpacto(i)).toBe("nov: 2 · dez: 1");
  });
  it("sem escala", () => {
    expect(resumoDias({ dias: [], por_competencia: [], resumo: "", sem_escala: true })).toBe("sem escala");
  });
});

describe("competência e percentual", () => {
  it("vira o ano", () => {
    expect(somarCompetencia("2026-12", 1)).toBe("2027-01");
    expect(somarCompetencia("2027-01", -1)).toBe("2026-12");
    expect(rotuloCompetencia("2026-11")).toBe("nov/2026");
  });
  it("percentual em base 1/10000", () => {
    expect(formatarPercentual(6067)).toBe("60,67%");
    expect(lerPercentual("60,67%")).toBe(6067);
    expect(lerPercentual("x")).toBeNull();
  });
});
