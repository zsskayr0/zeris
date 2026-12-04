import { describe, expect, it } from "vitest";
import { destinoSeguro } from "./rotas";

describe("destino depois do login", () => {
  it.each([
    [undefined, "/"],
    ["", "/"],
    ["/ajustes/sistema", "/ajustes/sistema"],
    ["/ajustes/sistema?aba=1", "/ajustes/sistema?aba=1"],
    ["https://site-malicioso.example", "/"],
    ["//site-malicioso.example", "/"],
    ["/\\site-malicioso.example", "/"],
    ["/entrar?voltar=/x", "/"],
    ["javascript:alert(1)", "/"],
  ])("%s → %s", (voltar, esperado) => {
    expect(destinoSeguro(voltar)).toBe(esperado);
  });
});
