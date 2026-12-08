import { createHash } from "node:crypto";
import { readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import type { Plugin } from "vite";
import { defineConfig } from "vitest/config";
import { montarSw } from "./pwa/montar.js";

type EntradaManifesto = { file: string; css?: string[]; assets?: string[]; imports?: string[]; dynamicImports?: string[] };

/** Tudo o que uma entrada do build carrega (arquivo, CSS, assets e imports, estáticos e dinâmicos), como URLs. */
function alcancaveis(manifesto: Record<string, EntradaManifesto>, entrada: string): Set<string> {
  const urls = new Set<string>();
  const vistos = new Set<string>();
  const visitar = (chave: string) => {
    const e = manifesto[chave];
    if (!e || vistos.has(chave)) return;
    vistos.add(chave);
    for (const f of [e.file, ...(e.css ?? []), ...(e.assets ?? [])]) urls.add(`/${f}`);
    for (const i of [...(e.imports ?? []), ...(e.dynamicImports ?? [])]) visitar(i);
  };
  visitar(entrada);
  return urls;
}

/**
 * Depois do build, escreve `dist/sw.js` a partir de `pwa/sw.js` com a lista da casca (tudo o que o build gerou e o
 * que veio de `public/`) e uma versão tirada do conteúdo: mudou um byte da casca, o aparelho troca o cache.
 * A prévia de documentos (`previa.html`, pdf.js e docx-preview) fica fora: só serve com rede e é pesada.
 */
function casca(): Plugin {
  let saida = "dist";
  return {
    name: "zeris-casca",
    apply: "build",
    configResolved(c) {
      saida = resolve(c.root, c.build.outDir);
    },
    closeBundle() {
      const listar = (dir: string): string[] =>
        readdirSync(dir).flatMap((n) => (statSync(join(dir, n)).isDirectory() ? listar(join(dir, n)) : [join(dir, n)]));
      const caminhoManifesto = join(saida, ".vite", "manifest.json");
      const manifesto = JSON.parse(readFileSync(caminhoManifesto, "utf8")) as Record<string, EntradaManifesto>;
      rmSync(join(saida, ".vite"), { recursive: true, force: true });
      const daCasca = alcancaveis(manifesto, "index.html");
      const soDaPrevia = [...alcancaveis(manifesto, "previa.html")].filter((u) => !daCasca.has(u));
      const fora = new Set(["/sw.js", "/previa.html", ...soDaPrevia]);
      const arquivos = listar(saida)
        .map((f) => ({ f, url: `/${relative(saida, f).replaceAll("\\", "/")}` }))
        .filter(({ url }) => !fora.has(url) && !url.endsWith(".map"))
        .sort((x, y) => x.url.localeCompare(y.url));
      const hash = createHash("sha256");
      for (const { f, url } of arquivos) hash.update(url).update(readFileSync(f));
      const versao = hash.digest("hex").slice(0, 12);
      const modelo = readFileSync(fileURLToPath(new URL("./pwa/sw.js", import.meta.url)), "utf8");
      writeFileSync(join(saida, "sw.js"), montarSw(modelo, versao, arquivos.map((a) => a.url)));
    },
  };
}

// Em desenvolvimento a interface roda no Vite (5173) e a API no `zeris serve` (8480).
// Suba o servidor aceitando esta origem: `zeris serve --origens http://localhost:5173`.
const servidor = process.env.ZERIS_SERVIDOR ?? "http://127.0.0.1:8480";

export default defineConfig({
  plugins: [react(), tailwindcss(), casca()],
  resolve: { alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) } },
  server: {
    port: 5173,
    strictPort: true,
    proxy: { "/api": servidor, "/health": servidor },
  },
  build: {
    sourcemap: false,
    manifest: true,
    // Duas páginas: o app e a prévia de documentos (que roda isolada num iframe com sandbox).
    rolldownOptions: { input: { app: fileURLToPath(new URL("./index.html", import.meta.url)), previa: fileURLToPath(new URL("./previa.html", import.meta.url)) } },
  },
  test: {
    globals: true,
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}"],
    setupFiles: ["./src/teste/preparar.ts"],
    restoreMocks: true,
  },
});
