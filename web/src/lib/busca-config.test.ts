import { describe, expect, it } from "vitest";
import { ancoraDe, buscarConfiguracoes } from "@/lib/busca-config";

const SECOES = [
  { id: "perfil", rotulo: "Perfil", grupo: "" },
  { id: "aparencia", rotulo: "Aparência", grupo: "Preferências" },
];

describe("busca das configurações", () => {
  it("acha sem acento, pelo título ou por palavras de apoio, com o título primeiro", () => {
    expect(buscarConfiguracoes("transparencia", SECOES)[0]).toMatchObject({
      titulo: "Reduzir transparência",
      onde: "Preferências › Aparência",
      ancora: "reduzir-transparencia",
    });
    expect(buscarConfiguracoes("noturno", SECOES).map((r) => r.titulo)).toEqual(["Tema"]);
  });

  it("não oferece seções que a pessoa não enxerga", () => {
    expect(buscarConfiguracoes("backup", SECOES)).toEqual([]);
    expect(buscarConfiguracoes("   ", SECOES)).toEqual([]);
  });

  it("âncora sem acento nem espaços", () => {
    expect(ancoraDe("Símbolo do avatar")).toBe("simbolo-do-avatar");
  });
});
