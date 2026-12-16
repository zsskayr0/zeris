// Importar ocorrências contra o servidor real (D51). O CSV parte do modelo baixado do próprio servidor e leva só nomes
// fictícios; o XLSX é o sintético do binário (`gerar-ocorrencias-sinteticas`, banco vazio), gravado só na pasta de saída
// do teste. Nunca uma planilha real (ADR 0016).
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { type APIRequestContext, expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

async function postar<T>(request: APIRequestContext, base: string, caminho: string, corpo: unknown, chave?: string): Promise<T> {
  const r = await request.post(`${base}${caminho}`, { data: corpo, headers: { Origin: base, ...(chave ? { "Idempotency-Key": chave } : {}) } });
  expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
  return (await r.json()) as T;
}

function xlsxSintetico(saida: string) {
  const dados = mkdtempSync(join(tmpdir(), "zeris-e2e-ocorrencias-"));
  const args = ["--dados", dados, "gerar-ocorrencias-sinteticas", "--saida", saida, "--inicio", "2026-01-05"];
  try {
    if (process.env.ZERIS_BIN) execFileSync(process.env.ZERIS_BIN, args);
    else execFileSync("cargo", ["run", "-q", "-p", "zeris-servidor", "--", ...args], { cwd: resolve(import.meta.dirname, "../..") });
  } finally {
    rmSync(dados, { recursive: true, force: true });
  }
}

test("importar ocorrências pelo modelo: decisões, aplicar, selo e reenvio; e o XLSX é lido", async ({ page, baseURL }, info) => {
  const base = baseURL!;
  const nome = "Ana Importada Exemplo";
  await page.setViewportSize({ width: 1600, height: 1000 });
  await entrarComoDirecao(page);
  const cargo = await postar<{ id: string }>(page.request, base, "/api/v1/cargos", { nome: "Cuidadora Importação" });
  await postar(page.request, base, "/api/v1/pessoas", { nome, tipo: "clt", inicio: "2026-01-01", cargo_id: cargo.id, tipo_escala: "expediente_5x2", turno: "D" }, "e2e-importacao-ana");
  const arquivo = info.outputPath("ocorrencias-ficticias.csv");

  await test.step("baixar o modelo e preencher", async () => {
    await page.goto("/ocorrencias");
    await page.getByRole("button", { name: "Importar ocorrências" }).click();
    const [modelo] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: "Baixar modelo (CSV)" }).click()]);
    const cabecalho = readFileSync(await modelo.path(), "utf8").trimEnd();
    const linhas = [
      `${nome};Falta;05/01/2026`,
      `${nome};Falta;05/01/2026`,
      `${nome};Tipo Inventado;06/01/2026`,
      "Pessoa Desconhecida Exemplo;Falta;07/01/2026",
      `${nome};Falta;05/01/2001`,
    ];
    writeFileSync(arquivo, `${cabecalho}\r\n${linhas.join("\r\n")}\r\n`, "utf8");
  });

  await test.step("enviar e ler a análise", async () => {
    await page.getByTestId("entrada-arquivo").setInputFiles(arquivo);
    await expect(page.getByRole("region", { name: "O que foi lido" })).toContainText("ocorrencias-ficticias.csv");
    await expect(page.getByRole("region", { name: "Linhas que não entram" })).toContainText("sem vínculo nesta data");
    await page.getByRole("button", { name: "Decidir" }).click();
  });

  await test.step("pessoa desconhecida e tipo desconhecido", async () => {
    const item = page.getByRole("listitem", { name: /^Pessoa Desconhecida Exemplo, 1 linha$/ });
    await item.getByRole("button", { name: "Ignorar" }).click();
    await expect(item).toContainText("Ignorar estas linhas");
    await page.getByRole("radio", { name: /^Tipos/ }).click();
    await page.getByRole("button", { name: /^Tipo para Tipo Inventado/ }).click();
    await page.getByRole("option", { name: "Falta", exact: true }).click();
    await page.getByRole("radio", { name: "Repetidas (1)" }).click();
    await expect(page.getByText(/fica de fora/)).toBeVisible();
    await page.getByRole("button", { name: "Ver a prévia" }).click();
  });

  await test.step("prévia e aplicar", async () => {
    await expect(page.getByRole("table", { name: "Contagens por tipo" })).toBeVisible();
    await page.getByRole("button", { name: "Aplicar 2 ocorrências" }).click();
    await page.getByRole("dialog", { name: /^Aplicar/ }).getByRole("button", { name: "Aplicar" }).click();
    await expect(page.getByRole("region", { name: "Importação aplicada" })).toBeVisible();
  });

  await test.step("a grade marca como importado; reenviar o mesmo arquivo abre o relatório", async () => {
    await page.getByRole("region", { name: "Conferir na grade" }).getByRole("link").first().click();
    await expect(page.getByText(/^importado/).first()).toBeVisible();
    await page.getByRole("button", { name: "Importar ocorrências" }).click();
    await page.getByTestId("entrada-arquivo").setInputFiles(arquivo);
    await expect(page.getByText("Este arquivo já foi importado: abrimos o relatório daquela vez.")).toBeVisible();
  });

  await test.step("o XLSX sintético é aceito e analisado", async () => {
    const xlsx = info.outputPath("ocorrencias-sinteticas.xlsx");
    xlsxSintetico(xlsx);
    await page.goto("/ocorrencias/importar");
    await page.getByTestId("entrada-arquivo").setInputFiles(xlsx);
    await expect(page.getByRole("region", { name: "O que foi lido" })).toContainText("ocorrencias-sinteticas.xlsx");
    await expect(page.getByRole("region", { name: "Tipos do arquivo" })).toBeVisible();
  });
});
