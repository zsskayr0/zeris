// @vitest-environment node
// Contraste dos tokens conferido por teste (ZERIS-FRONTEND.md §12): WCAG AA, nos dois temas e, para as cores de
// destaque (OKLCH com o matiz do perfil), em TODOS os matizes de 0 a 359 (spec F0-interface-v2 §4).
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const css = readFileSync(new URL("./styles.css", import.meta.url), "utf8");

function bloco(seletor: RegExp): string {
  const m = css.match(seletor);
  if (!m) throw new Error(`bloco não encontrado: ${seletor}`);
  return m[1]!;
}

/** Cor de um token: hex fixo, ou OKLCH com o matiz do perfil (`var(--matiz)`). */
type Cor = { hex: string } | { l: number; c: number };

function cores(trecho: string): Map<string, Cor> {
  const mapa = new Map<string, Cor>();
  for (const m of trecho.matchAll(/--color-([a-z-]+):\s*(#[0-9a-f]{6});/gi)) mapa.set(m[1]!, { hex: m[2]!.toLowerCase() });
  for (const m of trecho.matchAll(/--color-([a-z-]+):\s*oklch\(([\d.]+) ([\d.]+) var\(--matiz\)\);/g))
    mapa.set(m[1]!, { l: Number(m[2]), c: Number(m[3]) });
  return mapa;
}

/** Escuro = `@theme`; claro = escuro sobrescrito por `html[data-tema="claro"]`. */
const escuro = cores(bloco(/@theme \{([\s\S]*?)\n\}/));
const claro = new Map([...escuro, ...cores(bloco(/html\[data-tema="claro"\] \{([\s\S]*?)\n\}/))]);

/** sRGB linear de um hex. */
function linearDeHex(hex: string): [number, number, number] {
  return [1, 3, 5].map((i) => {
    const c = parseInt(hex.slice(i, i + 2), 16) / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  }) as [number, number, number];
}

/** sRGB linear de uma cor OKLCH (Björn Ottosson). */
function linearDeOklch(l: number, c: number, h: number): [number, number, number] {
  const a = c * Math.cos((h * Math.PI) / 180);
  const b = c * Math.sin((h * Math.PI) / 180);
  const l_ = (l + 0.3963377774 * a + 0.2158037573 * b) ** 3;
  const m_ = (l - 0.1055613458 * a - 0.0638541728 * b) ** 3;
  const s_ = (l - 0.0894841775 * a - 1.291485548 * b) ** 3;
  return [
    4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_,
    -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_,
    -0.0041960863 * l_ - 0.7034186147 * m_ + 1.707614701 * s_,
  ];
}

function linear(cor: Cor, matiz: number): [number, number, number] {
  return "hex" in cor ? linearDeHex(cor.hex) : linearDeOklch(cor.l, cor.c, matiz);
}

function luminancia([r, g, b]: [number, number, number]): number {
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contraste(a: Cor, b: Cor, matiz: number): number {
  const [l1, l2] = [luminancia(linear(a, matiz)), luminancia(linear(b, matiz))].sort((x, y) => y - x) as [number, number];
  return (l1 + 0.05) / (l2 + 0.05);
}

const TEXTO = 4.5; // texto normal
const CONTROLE = 3; // bordas de campos e indicador de foco (WCAG 1.4.11)
const MATIZES = Array.from({ length: 360 }, (_, i) => i);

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
  ["primaria", "campo", TEXTO],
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

  it.each(pares)("%s sobre %s tem contraste mínimo %d:1 em todos os matizes", (a, b, minimo) => {
    for (const matiz of MATIZES) {
      expect(contraste(t.get(a)!, t.get(b)!, matiz), `matiz ${matiz}`).toBeGreaterThanOrEqual(minimo);
    }
  });

  it("as cores de destaque cabem no sRGB em todos os matizes (sem corte de gamut)", () => {
    for (const [nome, cor] of t) {
      if ("hex" in cor) continue;
      for (const matiz of MATIZES) {
        for (const canal of linear(cor, matiz)) {
          expect(canal, `${nome}, matiz ${matiz}`).toBeGreaterThanOrEqual(-0.002);
          expect(canal, `${nome}, matiz ${matiz}`).toBeLessThanOrEqual(1.002);
        }
      }
    }
  });
});

describe("avatar", () => {
  const regra = css.match(/\.avatar \{[^}]*oklch\(([\d.]+) ([\d.]+) var\(--avatar-matiz, \d+\)\)[^}]*color: (#[0-9a-f]{6})/);

  it("iniciais legíveis sobre a cor do avatar em todos os matizes", () => {
    expect(regra).not.toBeNull();
    const fundo: Cor = { l: Number(regra![1]), c: Number(regra![2]) };
    for (const matiz of MATIZES) {
      expect(contraste({ hex: regra![3]! }, fundo, matiz), `matiz ${matiz}`).toBeGreaterThanOrEqual(TEXTO);
    }
  });
});
