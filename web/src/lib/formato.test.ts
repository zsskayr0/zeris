import { describe, expect, it } from "vitest";
import { formatarBytes, formatarDataHora, formatarInteiro, formatarQuando } from "./formato";

describe("formato", () => {
  it("mostra data e hora no fuso da casa", () => {
    expect(formatarDataHora("2026-12-04T14:50:00.000Z")).toBe("04/12/2026 às 11:50");
  });

  it("omite a data quando é hoje no fuso da casa", () => {
    const agora = new Date("2026-12-04T20:00:00.000Z"); // 17:00 em Brasília
    expect(formatarQuando("2026-12-04T14:50:00.000Z", agora)).toBe("11:50");
    expect(formatarQuando("2026-12-03T14:50:00.000Z", agora)).toBe("03/12/2026 às 11:50");
    // 01:30 UTC do dia 5 ainda é dia 4 em Brasília.
    expect(formatarQuando("2026-12-05T01:30:00.000Z", agora)).toBe("22:30");
  });

  it("formata tamanhos em base 1024 com vírgula", () => {
    expect(formatarBytes(0)).toBe("0 B");
    expect(formatarBytes(1023)).toBe("1.023 B");
    expect(formatarBytes(1536)).toBe("1,5 KB");
    expect(formatarBytes(50 * 1024 * 1024)).toBe("50,0 MB");
    expect(formatarBytes(200 * 1024 ** 3)).toBe("200 GB");
  });

  it("separa milhares com ponto", () => {
    expect(formatarInteiro(12345)).toBe("12.345");
  });
});
