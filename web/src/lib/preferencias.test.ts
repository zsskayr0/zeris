// Preferências efetivas no <html> e a pré-pintura (public/preferencias-iniciais.js), que espelha `aplicar`.
import { readFileSync } from "node:fs";
import { afterEach, describe, expect, it, vi } from "vitest";
import { aplicar, efetivos, PADRAO } from "@/lib/preferencias";

// O Vitest roda em web/ (no ambiente jsdom, `import.meta.url` não é um caminho de arquivo).
const prePintura = readFileSync("public/preferencias-iniciais.js", "utf8");

/** Simula o aparelho: as consultas listadas casam, as outras não. */
function aparelho(...casam: string[]) {
  vi.stubGlobal("matchMedia", (q: string) => ({ matches: casam.includes(q), media: q, addEventListener() {}, removeEventListener() {} }));
}

afterEach(() => {
  vi.unstubAllGlobals();
  document.cookie = "zeris-pref=; Max-Age=0; Path=/";
  for (const k of Object.keys(document.documentElement.dataset)) delete document.documentElement.dataset[k];
});

describe("transparência (D27)", () => {
  it("o pedido do sistema por menos transparência não desliga o vidro", () => {
    aparelho("(prefers-reduced-transparency: reduce)");
    expect(efetivos(PADRAO).transparencia).toBe("completa");
    aplicar(PADRAO);
    expect(document.documentElement.dataset.transparencia).toBe("completa");
  });

  it("só a escolha do perfil reduz", () => {
    aparelho();
    expect(efetivos({ ...PADRAO, transparencia: "reduzida" }).transparencia).toBe("reduzida");
  });

  it("a pré-pintura segue a mesma regra", () => {
    aparelho("(prefers-reduced-transparency: reduce)");
    new Function(prePintura)();
    expect(document.documentElement.dataset.transparencia).toBe("completa");

    document.cookie = "zeris-pref=t=claro.r=reduzida; Path=/";
    new Function(prePintura)();
    expect(document.documentElement.dataset.transparencia).toBe("reduzida");
    expect(document.documentElement.dataset.tema).toBe("claro");
  });

  it("tema e movimento continuam seguindo o aparelho quando a escolha é \"sistema\"", () => {
    aparelho("(prefers-color-scheme: light)", "(prefers-reduced-motion: reduce)");
    expect(efetivos({ ...PADRAO, tema: "sistema" })).toMatchObject({ tema: "claro", movimento: "reduzido" });
  });
});
