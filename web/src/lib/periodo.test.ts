import { describe, expect, it } from "vitest";
import { aplicarPeriodo, type LinhaPeriodo } from "@/lib/periodo";

const L = (id: string, chave: string, inicio: string | null, fim: string | null): LinhaPeriodo => ({ id, chave, texto: chave, inicio, fim });
const resumo = (l: LinhaPeriodo[]) => l.map((x) => `${x.chave} ${x.inicio ?? "∞"}..${x.fim ?? "hoje"}${x.novo ? " *" : ""}`);

describe("aplicarPeriodo (prévia)", () => {
  const serie = [L("1", "A", "2020-01-01", "2024-01-01"), L("2", "B", "2024-01-01", null)];

  it("período no meio de uma linha a parte em duas", () => {
    const r = aplicarPeriodo(serie, { inicio: "2022-03-01", ultimoDia: "2022-05-31", valor: { chave: "C", texto: "C" } });
    expect(resumo(r)).toEqual(["A 2020-01-01..2022-03-01", "C 2022-03-01..2022-06-01 *", "A 2022-06-01..2024-01-01", "B 2024-01-01..hoje"]);
  });

  it("sem fim vai até hoje e come o que vinha depois", () => {
    const r = aplicarPeriodo(serie, { inicio: "2023-01-01", ultimoDia: null, valor: { chave: "C", texto: "C" } });
    expect(resumo(r)).toEqual(["A 2020-01-01..2023-01-01", "C 2023-01-01..hoje *"]);
  });

  it("mesmo valor dos vizinhos funde", () => {
    const r = aplicarPeriodo(serie, { inicio: "2023-01-01", ultimoDia: "2023-12-31", valor: { chave: "A", texto: "A" } });
    expect(resumo(r)).toEqual(["A 2020-01-01..2024-01-01 *", "B 2024-01-01..hoje"]);
  });

  it("antes da primeira linha deixa um vão; linha sem início (desde sempre) é cortada", () => {
    const r = aplicarPeriodo([L("1", "A", null, null)], { inicio: "2024-01-15", ultimoDia: "2025-05-31", valor: { chave: "B", texto: "B" } });
    expect(resumo(r)).toEqual(["A ∞..2024-01-15", "B 2024-01-15..2025-06-01 *", "A 2025-06-01..hoje"]);
  });

  it("valor vazio apaga o trecho", () => {
    const r = aplicarPeriodo([L("1", "9000", "2020-01-01", null)], { inicio: "2022-01-01", ultimoDia: "2022-12-31", valor: null });
    expect(resumo(r)).toEqual(["9000 2020-01-01..2022-01-01", "9000 2023-01-01..hoje"]);
  });
});
