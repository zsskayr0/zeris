import { describe, expect, it } from "vitest";
import { competencias, iniciaisDe, intervalo, mover, nomeCurto, rotuloIntervalo } from "@/lib/escala-periodo";

describe("períodos da escala", () => {
  it("semana vai de segunda a domingo, inclusive quando a âncora é domingo", () => {
    expect(intervalo("semana", "2026-12-15")).toEqual({ de: "2026-12-14", ate: "2026-12-20" });
    expect(intervalo("semana", "2026-12-20")).toEqual({ de: "2026-12-14", ate: "2026-12-20" });
    expect(intervalo("semana", "2026-12-14")).toEqual({ de: "2026-12-14", ate: "2026-12-20" });
  });
  it("quinzena: 1–15 e 16–fim do mês", () => {
    expect(intervalo("quinzena", "2026-12-15")).toEqual({ de: "2026-12-01", ate: "2026-12-15" });
    expect(intervalo("quinzena", "2026-12-16")).toEqual({ de: "2026-12-16", ate: "2026-12-31" });
    expect(intervalo("quinzena", "2028-02-20")).toEqual({ de: "2028-02-16", ate: "2028-02-29" });
  });
  it("mover anda o período da visão", () => {
    expect(mover("dia", "2026-12-31", 1)).toBe("2027-01-01");
    expect(mover("semana", "2026-12-28", 1)).toBe("2027-01-04");
    expect(mover("mes", "2026-12-15", 1)).toBe("2027-01-01");
    expect(mover("mes", "2026-03-31", -1)).toBe("2026-02-01");
    expect(mover("quinzena", "2026-12-03", 1)).toBe("2026-12-16");
    expect(mover("quinzena", "2026-12-20", 1)).toBe("2027-01-01");
    expect(mover("quinzena", "2026-01-02", -1)).toBe("2025-12-16");
    expect(mover("quinzena", "2026-12-20", -1)).toBe("2026-12-01");
  });
  it("competências tocadas e rótulos", () => {
    expect(competencias("2026-12-28", "2027-01-03")).toEqual(["2026-12", "2027-01"]);
    expect(competencias("2026-12-14", "2026-12-20")).toEqual(["2026-12"]);
    expect(rotuloIntervalo("2026-12-14", "2026-12-20")).toBe("14–20 dez/2026");
    expect(rotuloIntervalo("2026-12-28", "2027-01-03")).toBe("28 dez/2026–3 jan/2027");
    expect(rotuloIntervalo("2026-12-29", "2026-12-31")).toBe("29–31 dez/2026");
  });
  it("nomes curtos e iniciais", () => {
    expect(nomeCurto("Fábio Imaginário Souza")).toBe("Fábio I.");
    expect(nomeCurto("Ana")).toBe("Ana");
    expect(nomeCurto("Maria da Silva")).toBe("Maria S.");
    expect(iniciaisDe("Fábio Imaginário Souza")).toBe("FS");
    expect(iniciaisDe("Ana")).toBe("A");
  });
});
