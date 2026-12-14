// F4, fatia 1, contra o servidor real: importar uma pasta fictícia pelo comando → aceitar as sugestões da pasta →
// desfazer → aceitar de novo → o cruzamento mostra o atestado sem ocorrência → criar a ocorrência → ele sai da lista.
// Arquivos e nomes inventados (ADR 0016).
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { expect, test } from "@playwright/test";
import { entrarComoDirecao, USUARIO_DIRECAO } from "./direcao";

const porta = process.env.ZERIS_E2E_PORTA ?? "18490";

/** `zeris documentos importar` sobre o mesmo banco do servidor de teste. */
function importar(pasta: string) {
  const dados = readFileSync(join(tmpdir(), `zeris-e2e-dados-${porta}.txt`), "utf8");
  const args = ["--dados", dados, "documentos", "importar", pasta, "--usuario", USUARIO_DIRECAO];
  const bin = process.env.ZERIS_BIN;
  if (bin) execFileSync(bin, args, { stdio: "pipe" });
  else execFileSync("cargo", ["run", "-q", "-p", "zeris-servidor", "--", ...args], { cwd: resolve(import.meta.dirname, "../.."), stdio: "pipe" });
}

test("importar uma pasta → classificar em massa → desfazer → cruzamento → criar a ocorrência", async ({ page, baseURL }) => {
  const s = `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
  const nome = `Pasta ${s} Sintética`;
  await page.setViewportSize({ width: 1500, height: 1000 });
  await entrarComoDirecao(page);
  const headers = { Origin: baseURL!, "Idempotency-Key": crypto.randomUUID() };
  const cargo = await page.request.post("/api/v1/cargos", { headers, data: { nome: `Cuidadora Documentos ${s}` } });
  expect(cargo.ok()).toBe(true);
  const pessoa = await page.request.post("/api/v1/pessoas", {
    headers: { ...headers, "Idempotency-Key": crypto.randomUUID() },
    data: { nome, tipo: "clt", inicio: "2026-01-05", cargo_id: (await cargo.json()).id, tipo_escala: "expediente_5x2", turno: "D" },
  });
  expect(pessoa.ok(), await pessoa.text()).toBe(true);

  const raiz = mkdtempSync(join(tmpdir(), "zeris-e2e-drive-"));
  try {
    mkdirSync(join(raiz, nome));
    writeFileSync(join(raiz, nome, `atestado ${s}.pdf`), `%PDF-1.4\n% atestado inventado ${s}\n%%EOF\n`);
    writeFileSync(join(raiz, nome, `comprovante ${s}.pdf`), `%PDF-1.4\n% comprovante inventado ${s}\n%%EOF\n`);
    writeFileSync(join(raiz, "planilha.xlsx"), "não aceito");
    importar(raiz);
  } finally {
    rmSync(raiz, { recursive: true, force: true });
  }

  await page.goto("/documentos/importacoes");
  await expect(page.getByRole("button", { name: /2 novos/ }).first()).toBeVisible();

  await page.goto("/documentos/a-classificar");
  const fila = page.getByRole("list", { name: "Fila" });
  const aceitar = async () => {
    const grupo = fila.getByRole("listitem").filter({ has: page.getByRole("checkbox", { name: new RegExp(`Selecionar a pasta .*${nome}`) }) });
    await grupo.getByRole("button", { name: "Aceitar sugestões" }).click();
    const dlg = page.getByRole("dialog", { name: "Aceitar sugestões" });
    await dlg.getByRole("button", { name: /^Aceitar [1-9]/ }).click();
  };
  await aceitar();
  const atestado = fila.getByRole("button", { name: new RegExp(`atestado ${s}`) });
  await expect(atestado).toHaveCount(0);
  await page.getByRole("button", { name: "Desfazer" }).click();
  await expect(page.getByText("Desfeito.")).toBeVisible();
  await expect(atestado).toBeVisible();
  await aceitar();
  await expect(atestado).toHaveCount(0);

  await page.goto("/documentos/cruzamento");
  const item = page.getByRole("list", { name: "Atestados sem ocorrência" }).getByRole("listitem").filter({ hasText: nome });
  await item.getByRole("button", { name: "Criar ocorrência" }).click();
  const criar = page.getByRole("dialog", { name: "Criar ocorrência" });
  // O documento importado não tem data própria: a tela pede, não usa a do arquivo.
  await expect(criar.getByRole("button", { name: "Criar" })).toBeDisabled();
  await criar.getByRole("textbox", { name: "De" }).fill("10/11/2026");
  await criar.getByRole("textbox", { name: "De" }).blur();
  await criar.getByRole("button", { name: "Criar" }).click();
  await expect(page.getByText("Ocorrência criada.")).toBeVisible();
  await expect(item).toHaveCount(0);
});
