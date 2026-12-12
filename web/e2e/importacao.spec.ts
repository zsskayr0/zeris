// Importação do Sentinela contra o servidor real (F2, fatia 1b). A planilha é a sintética do próprio binário
// (`gerar-sentinela-sintetico`, com um banco vazio: nomes "Ana Exemplo", "Bruno de Teste" e externos de exemplo), gravada
// só na pasta de saída do teste; nunca a planilha real (ADR 0016). O telefone do externo é montado na execução.
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { type APIRequestContext, expect, type Page, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

const telefone = (final: string) => ["(", "6", "7", ") ", "9", "8", "7", "6", "5", "-", final].join("");

async function postar<T>(request: APIRequestContext, base: string, caminho: string, corpo: unknown, chave?: string): Promise<T> {
  const r = await request.post(`${base}${caminho}`, { data: corpo, headers: { Origin: base, ...(chave ? { "Idempotency-Key": chave } : {}) } });
  expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
  return (await r.json()) as T;
}

function planilhaSintetica(saida: string) {
  const dados = mkdtempSync(join(tmpdir(), "zeris-e2e-sentinela-"));
  const args = ["--dados", dados, "gerar-sentinela-sintetico", "--saida", saida, "--inicio", "2026-01-05"];
  try {
    if (process.env.ZERIS_BIN) execFileSync(process.env.ZERIS_BIN, args);
    else execFileSync("cargo", ["run", "-q", "-p", "zeris-servidor", "--", ...args], { cwd: resolve(import.meta.dirname, "../..") });
  } finally {
    rmSync(dados, { recursive: true, force: true });
  }
}

const item = (page: Page, nome: string) => page.getByRole("listitem", { name: new RegExp(`^${nome}, \\d+ linhas?$`) });

test("importar a planilha sintética: decisões, Pago, aplicar, selo legado e reenvio", async ({ page, baseURL }, info) => {
  const base = baseURL!;
  const arquivo = info.outputPath("sentinela-sintetico.xlsx");
  planilhaSintetica(arquivo);
  await page.setViewportSize({ width: 1600, height: 1000 });
  await entrarComoDirecao(page);

  await test.step("“Ana Exemplo” cadastrada à mão antes (o casamento é pelo nome)", async () => {
    const cargo = await postar<{ id: string }>(page.request, base, "/api/v1/cargos", { nome: "Cuidadora Importação" });
    await postar(
      page.request,
      base,
      "/api/v1/pessoas",
      { nome: "Ana Exemplo", telefone: telefone("1357"), tipo: "clt", inicio: "2026-01-01", cargo_id: cargo.id, tipo_escala: "expediente_5x2", turno: "D" },
      "e2e-importacao-ana",
    );
  });

  await test.step("enviar e ler a análise", async () => {
    await page.goto("/ocorrencias");
    await page.getByRole("button", { name: "Importar do Sentinela" }).click();
    await page.getByTestId("entrada-arquivo").setInputFiles(arquivo);
    const lido = page.getByRole("region", { name: "O que foi lido" });
    await expect(lido).toContainText("Eventos - Interno");
    await expect(lido).toContainText("Eventos - Externo");
    await expect(page.getByRole("region", { name: "Linhas que não entram" })).toBeVisible();
    await page.getByRole("button", { name: "Decidir" }).click();
  });

  await test.step("nomes: externo com telefone e PIX; os outros ignorados pelo teclado", async () => {
    const externa = item(page, "Externa Exemplo");
    await externa.getByRole("button", { name: "Criar externo" }).click();
    await externa.getByLabel("Telefone").fill(telefone("8642"));
    await externa.getByLabel("Chave PIX").fill("pix-sintetico@exemplo.invalid");
    await externa.getByRole("button", { name: "Criar externo" }).click();
    await expect(externa).toContainText("Criar pessoa externa com este nome");
    for (const nome of ["Bruno de Teste", "Pessoa Desconhecida Exemplo", "Externo de Teste"]) {
      await item(page, nome).focus();
      await page.keyboard.press("i");
      await expect(item(page, nome)).toContainText("Ignorar estas linhas");
    }
  });

  await test.step("linha sem tipo e a repetida", async () => {
    await page.getByRole("radio", { name: /^Linhas/ }).click();
    await page.getByRole("button", { name: /^Tipo da linha/ }).click();
    await page.getByRole("option", { name: "Falta", exact: true }).click();
    await expect(page.getByRole("radio", { name: "Linhas (0)" })).toBeVisible();
    await page.getByRole("radio", { name: /^Repetidas/ }).click();
    await expect(page.getByText(/fica de fora/)).toBeVisible();
    await page.getByRole("button", { name: "Ver a prévia" }).click();
  });

  await test.step("prévia: a hipótese do Pago pede resposta; aplicar", async () => {
    await expect(page.getByRole("table", { name: "Contagens por tipo" })).toBeVisible();
    const confirmar = page.getByRole("button", { name: "Confirme a coluna Pago" });
    if (await confirmar.isVisible()) {
      await expect(confirmar).toBeDisabled();
      await page.getByRole("button", { name: "Registrar como pagos, sem data" }).click();
    }
    await page.getByRole("button", { name: /^Aplicar \d+ ocorrências?$/ }).click();
    await page.getByRole("dialog", { name: /^Aplicar/ }).getByRole("button", { name: "Aplicar" }).click();
    await expect(page.getByRole("region", { name: "Importação aplicada" })).toBeVisible();
  });

  await test.step("a grade mostra o selo de legado; reenviar o mesmo arquivo abre o relatório", async () => {
    await page.getByRole("region", { name: "Conferir na grade" }).getByRole("link").first().click();
    await expect(page.getByText(/^legado/).first()).toBeVisible();
    await page.getByRole("button", { name: "Importar do Sentinela" }).click();
    await page.getByTestId("entrada-arquivo").setInputFiles(arquivo);
    await expect(page.getByText("Este arquivo já foi importado: abrimos o relatório daquela vez.")).toBeVisible();
    await expect(page.getByRole("region", { name: "Importação aplicada" })).toBeVisible();
  });
});
