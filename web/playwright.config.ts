import { defineConfig, devices } from "@playwright/test";

// Fluxos críticos contra o servidor real (e2e/servidor.mjs), com a interface já compilada em web/dist.
// Localmente, ZERIS_PW_CANAL=msedge (ou chrome) usa o navegador instalado em vez de baixar o Chromium.
const porta = process.env.ZERIS_E2E_PORTA ?? "18490";
const canal = process.env.ZERIS_PW_CANAL;

export default defineConfig({
  testDir: "e2e",
  fullyParallel: false,
  workers: 1,
  forbidOnly: !!process.env.CI,
  reporter: process.env.CI ? [["github"], ["list"]] : "list",
  use: {
    baseURL: `http://127.0.0.1:${porta}`,
    locale: "pt-BR",
    timezoneId: "America/Sao_Paulo",
    trace: "retain-on-failure",
  },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"], ...(canal ? { channel: canal } : {}) } }],
  webServer: {
    command: "node e2e/servidor.mjs",
    url: `http://127.0.0.1:${porta}/health/ready`,
    timeout: 300_000,
    reuseExistingServer: false,
    stdout: "pipe",
  },
});
