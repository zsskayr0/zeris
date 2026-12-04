// @vitest-environment node
// Contraste dos tokens conferido por teste (ZERIS-FRONTEND.md §12): WCAG AA.
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const css = readFileSync(new URL("./styles.css", import.meta.url), "utf8");

function bloco(seletor: RegExp): string {
  const m = css.match(seletor);
  if (!m) throw new Error(`bloco não encontrado: ${seletor}`);
  return m[1]!;
}

function cores(trecho: string): Map<string, string> {
  const mapa = new Map<string, string>();
  for (const m of trecho.matchAll(/--color-([a-z-]+):\s*(#[0-9a-f]{6});/gi)) mapa.set(m[1]!, m[2]!.toLowerCase());
  return mapa;
}

/** Escuro = `@theme`; claro = escuro sobrescrito por `html[data-tema="claro"]`. */
const escuro = cores(bloco(/@theme \{([\s\S]*?)\n\}/));
const claro = new Map([...escuro, ...cores(bloco(/html\[data-tema="claro"\] \{([\s\S]*?)\n\}/))]);

function luminancia(hex: string): number {
  const canais = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  const [r, g, b] = canais.map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4)) as [
    number,
    number,
    number,
  ];
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contraste(a: string, b: string): number {
  const [l1, l2] = [luminancia(a), luminancia(b)].sort((x, y) => y - x) as [number, number];
  return (l1 + 0.05) / (l2 + 0.05);
}

const TEXTO = 4.5; // texto normal
const CONTROLE = 3; // bordas de campos e indicador de foco (WCAG 1.4.11)

const pares: Array<[string, string, number]> = [
  ["texto", "fundo", TEXTO],
  ["texto", "superficie", TEXTO],
  ["texto", "superficie-forte", TEXTO],
  ["texto", "superficie-elevada", TEXTO],
  ["texto", "campo", TEXTO],
  ["texto", "primaria-fundo", TEXTO],
  ["texto-suave", "fundo", TEXTO],
  ["texto-suave", "superficie-elevada", TEXTO],
  ["texto-suave", "campo", TEXTO],
  ["texto-fraco", "fundo", TEXTO],
  ["texto-fraco", "superficie", TEXTO],
  ["texto-fraco", "superficie-elevada", TEXTO],
  ["texto-fraco", "campo", TEXTO],
  ["texto-suave", "superficie", TEXTO],
  ["texto-suave", "superficie-forte", TEXTO],
  ["sobre-primaria", "primaria", TEXTO],
  ["sobre-primaria", "primaria-forte", TEXTO],
  ["primaria", "fundo", TEXTO],
  ["primaria", "superficie", TEXTO],
  ["primaria", "superficie-elevada", TEXTO],
  ["primaria", "primaria-fundo", TEXTO],
  ["perigo", "perigo-fundo", TEXTO],
  ["perigo", "fundo", TEXTO],
  ["aviso", "aviso-fundo", TEXTO],
  ["sucesso", "sucesso-fundo", TEXTO],
  ["info", "info-fundo", TEXTO],
  ["texto", "perigo-fundo", TEXTO],
  ["texto", "aviso-fundo", TEXTO],
  ["texto", "sucesso-fundo", TEXTO],
  ["texto", "info-fundo", TEXTO],
  ["borda-controle", "fundo", CONTROLE],
  ["borda-controle", "superficie", CONTROLE],
  ["borda-controle", "superficie-elevada", CONTROLE],
  ["foco", "fundo", CONTROLE],
  ["foco", "superficie", CONTROLE],
  ["foco", "superficie-elevada", CONTROLE],
  ["foco", "campo", CONTROLE],
];

describe.each([
  ["escuro", escuro],
  ["claro", claro],
])("tokens de cor do tema %s", (_tema, t) => {
  it("todos os tokens dos pares existem", () => {
    for (const [a, b] of pares) {
      expect(t.has(a), a).toBe(true);
      expect(t.has(b), b).toBe(true);
    }
  });

  it.each(pares)("%s sobre %s tem contraste mínimo %d:1", (a, b, minimo) => {
    expect(contraste(t.get(a)!, t.get(b)!)).toBeGreaterThanOrEqual(minimo);
  });
});
