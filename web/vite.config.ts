import { fileURLToPath } from "node:url";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// Em desenvolvimento a interface roda no Vite (5173) e a API no `zeris serve` (8480).
// Suba o servidor aceitando esta origem: `zeris serve --origens http://localhost:5173`.
const servidor = process.env.ZERIS_SERVIDOR ?? "http://127.0.0.1:8480";

export default defineConfig({
  plugins: [react(), tailwindcss()],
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
