import { describe, expect, it } from "vitest";
import { descreverProtecao } from "./SeloProtecao";

describe("selo de proteção", () => {
  const agora = new Date("2026-12-04T18:00:00.000Z");

  it("em dia mostra o horário", () => {
    const d = descreverProtecao({ situacao: "em_dia", protegido_ate: "2026-12-04T17:55:00.000Z" }, agora);
    expect(d.texto).toBe("Protegido às 14:55");
    expect(d.tom).toBe("sucesso");
  });

  it("atrasado avisa com a data quando não é hoje", () => {
    const d = descreverProtecao({ situacao: "atrasado", protegido_ate: "2026-12-02T17:55:00.000Z" }, agora);
    expect(d.texto).toBe("Backup atrasado · último 02/12/2026 às 14:55");
    expect(d.tom).toBe("perigo");
  });

  it("sem backup não finge proteção", () => {
    const d = descreverProtecao({ situacao: "sem_backup", protegido_ate: null }, agora);
    expect(d.texto).toBe("Sem backup externo");
    expect(d.tom).toBe("aviso");
  });
});
