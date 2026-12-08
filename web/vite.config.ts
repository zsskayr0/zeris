import { createHash } from "node:crypto";
import { readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import type { Plugin } from "vite";
import { defineConfig } from "vitest/config";
import { montarSw } from "./pwa/montar.js";

/**
 * Depois do build, escreve `dist/sw.js` a partir de `pwa/sw.js` com a lista da casca (tudo o que o build gerou e o
 * que veio de `public/`) e uma versão tirada do conteúdo: mudou um byte da casca, o aparelho troca o cache.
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
      const arquivos = listar(saida)
        .map((f) => ({ f, url: `/${relative(saida, f).replaceAll("\\", "/")}` }))
        .filter(({ url }) => url !== "/sw.js" && !url.endsWith(".map"))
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
  build: { sourcemap: false },
  test: {
    globals: true,
    environment: "jsdom",
    include: ["src/**/*.test.{ts,tsx}"],
    setupFiles: ["./src/teste/preparar.ts"],
    restoreMocks: true,
  },
});
