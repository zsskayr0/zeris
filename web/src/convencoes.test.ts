// @vitest-environment node
// Lint das convenções de interface (ADR 0009, ZERIS-FRONTEND.md §12), sem dependência extra.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const raiz = fileURLToPath(new URL(".", import.meta.url));

function arquivos(dir: string): string[] {
  return readdirSync(dir).flatMap((nome) => {
    const caminho = join(dir, nome);
    if (statSync(caminho).isDirectory()) return arquivos(caminho);
    return /\.tsx?$/.test(nome) && !/\.test\.tsx?$/.test(nome) && !nome.endsWith(".d.ts") ? [caminho] : [];
  });
}

const fontes = arquivos(raiz).map((caminho) => ({ caminho, texto: readFileSync(caminho, "utf8") }));

describe("convenções de interface", () => {
  it("encontra os fontes", () => {
    expect(fontes.length).toBeGreaterThan(5);
  });

  it.each([
    ["classe arbitrária do Tailwind (use um token)", /\b[a-z][\w-]*-\[[^\]\s]+\]/],
    ["cor literal (use um token)", /#[0-9a-fA-F]{3,8}\b|rgba?\(/],
    ["window.confirm/alert/prompt (ZERIS-FRONTEND §1)", /\b(window\.)?(confirm|alert|prompt)\(/],
    ["<select> nativo (use <Seletor>, D26)", /<select\b/],
    ["innerHTML perigoso", /dangerouslySetInnerHTML/],
    ["localStorage/sessionStorage (a casca não guarda dados, D3)", /\b(localStorage|sessionStorage)\b/],
    ["dica nativa do navegador via title= (use <Dica>, D26)", /\stitle=/],
    ["seletor nativo de data/hora/cor (D26)", /type=["'](date|time|datetime-local|month|week|color)["']/],
    ["<datalist> nativo (use <Seletor>, D26)", /<datalist\b/],
  ])("sem %s", (_nome, padrao) => {
    const ocorrencias = fontes.filter((f) => padrao.test(f.texto)).map((f) => f.caminho);
    expect(ocorrencias).toEqual([]);
  });

  // Exceção única e revisada: escolher arquivo exige `<input type="file">` (só ele abre o seletor de arquivos do
  // sistema operacional). Fica oculto e encapsulado em `AreaArquivo`; nenhum outro arquivo pode usá-lo.
  it("<input type=\"file\"> só em componentes/ui/arquivo.tsx", () => {
    const comArquivo = fontes
      .filter((f) => /type=["']file["']/.test(f.texto))
      .map((f) => relative(raiz, f.caminho).replaceAll("\\", "/"));
    expect(comArquivo).toEqual(["componentes/ui/arquivo.tsx"]);
  });

  it("todo <form> tem noValidate (os balões de validação do navegador não aparecem, D26)", () => {
    const semNoValidate = fontes.flatMap((f) =>
      [...f.texto.matchAll(/<form\b[^>]*>/g)].filter((m) => !/\bnoValidate\b/.test(m[0])).map(() => f.caminho),
    );
    expect(semNoValidate).toEqual([]);
  });
});
