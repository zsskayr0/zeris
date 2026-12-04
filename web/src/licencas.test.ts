// @vitest-environment node
// Toda fonte empacotada tem a licença registrada em src/assets/licencas.json (gerado por `npm run licencas`).
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const pacote = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8")) as {
  dependencies: Record<string, string>;
};
const registro = JSON.parse(readFileSync(new URL("./assets/licencas.json", import.meta.url), "utf8")) as {
  fontes: Array<{ pacote: string; versao: string; licenca: string }>;
  textos: Record<string, string>;
};

describe("licenças das fontes", () => {
  const fontes = Object.entries(pacote.dependencies).filter(([n]) => n.startsWith("@fontsource/") || n.startsWith("@fontsource-variable/"));

  it.each(fontes)("%s está registrada na versão instalada, com licença livre e texto", (nome, versao) => {
    const item = registro.fontes.find((f) => f.pacote === nome);
    expect(item, `rode npm run licencas`).toBeDefined();
    expect(item!.versao).toBe(versao);
    expect(item!.licenca).toBe("OFL-1.1");
    expect(registro.textos[item!.licenca]).toContain("SIL OPEN FONT LICENSE");
  });
});
