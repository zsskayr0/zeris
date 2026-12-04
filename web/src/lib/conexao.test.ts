import { describe, expect, it } from "vitest";
import { servidorFalso } from "@/teste/servidor";
import { classificar, sondar } from "./conexao";

describe("conexão", () => {
  const desde = new Date("2026-12-04T17:32:00.000Z");

  it("sem internet no aparelho vem antes de qualquer sondagem", () => {
    expect(classificar(false, "pronto", null)).toEqual({ tipo: "sem_internet" });
    expect(classificar(false, "falha_do_servidor", desde)).toEqual({ tipo: "sem_internet" });
  });

  it("distingue servidor inacessível de servidor fora do ar", () => {
    expect(classificar(true, "sem_resposta", null)).toEqual({ tipo: "inacessivel" });
    expect(classificar(true, "falha_do_servidor", desde)).toEqual({ tipo: "fora_do_ar", desde });
  });

  it("antes da primeira sondagem não alarma", () => {
    expect(classificar(true, undefined, null)).toEqual({ tipo: "ok" });
    expect(classificar(true, "pronto", null)).toEqual({ tipo: "ok" });
  });

  it("sondagem traduz as respostas de /health/ready", async () => {
    servidorFalso({ "GET /health/ready": () => ({ status: 200, corpo: { banco: true, disco: true } }) });
    expect(await sondar()).toBe("pronto");
    servidorFalso({ "GET /health/ready": () => ({ status: 503, corpo: { banco: false, disco: true } }) });
    expect(await sondar()).toBe("falha_do_servidor");
    servidorFalso({
      "GET /health/ready": () => {
        throw new TypeError("Failed to fetch");
      },
    });
    expect(await sondar()).toBe("sem_resposta");
  });
});
