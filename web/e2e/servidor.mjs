// Sobe um ZERIS de verdade para o Playwright, com banco temporário que nasce vazio (sem dados reais, ADR 0016).
// Use ZERIS_BIN para apontar um binário já compilado (CI); sem ele, roda `cargo run`.
import { spawn } from "node:child_process";
import { mkdtempSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const porta = process.env.ZERIS_E2E_PORTA ?? "18490";
const raiz = resolve(import.meta.dirname, "../..");
// No Windows o Playwright encerra o servidor à força e a limpeza do fim não roda: apaga as sobras antigas.
for (const nome of readdirSync(tmpdir()).filter((n) => n.startsWith("zeris-e2e-") && !n.endsWith(".txt"))) {
  const caminho = join(tmpdir(), nome);
  if (Date.now() - statSync(caminho).mtimeMs > 10 * 60_000) rmSync(caminho, { recursive: true, force: true });
}
const dados = mkdtempSync(join(tmpdir(), "zeris-e2e-"));
// Onde está o banco deste servidor, para o teste que roda um comando do `zeris` sobre ele (importar documentos).
writeFileSync(join(tmpdir(), `zeris-e2e-dados-${porta}.txt`), dados);
const origem = `http://127.0.0.1:${porta}`;
const args = ["--dados", dados, "serve", "--endereco", `127.0.0.1:${porta}`, "--origens", origem];
args.push("--web", join(raiz, "web", "dist"));

const bin = process.env.ZERIS_BIN;
const filho = bin
  ? spawn(bin, args, { stdio: "inherit" })
  : spawn("cargo", ["run", "-q", "-p", "zeris-servidor", "--", ...args], { cwd: raiz, stdio: "inherit" });

const limpar = () => rmSync(dados, { recursive: true, force: true });
for (const sinal of ["SIGINT", "SIGTERM"]) process.on(sinal, () => filho.kill(sinal));
filho.on("exit", (codigo) => {
  limpar();
  process.exit(codigo ?? 0);
});
