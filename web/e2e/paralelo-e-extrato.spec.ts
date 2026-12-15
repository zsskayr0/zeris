// F4, fatia 2, contra o servidor real: o mês aprovado entra no extrato da ficha, o ZIP dos atestados sai da Folha do mês
// e a competência em paralelo lê uma planilha montada aqui (nomes e valores sintéticos; ADR 0016).
import { readFile } from "node:fs/promises";
import { crc32 } from "node:zlib";
import { expect, test } from "@playwright/test";
import { entrarComoDirecao } from "./direcao";

/** ZIP sem compressão, o bastante para um XLSX. */
function zip(arquivos: Array<[string, string]>): Buffer {
  const partes: Buffer[] = [];
  const indice: Buffer[] = [];
  let posicao = 0;
  for (const [nome, texto] of arquivos) {
    const n = Buffer.from(nome);
    const d = Buffer.from(texto);
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt32LE(crc32(d), 14);
    local.writeUInt32LE(d.length, 18);
    local.writeUInt32LE(d.length, 22);
    local.writeUInt16LE(n.length, 26);
    const central = Buffer.alloc(46);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE(20, 4);
    central.writeUInt16LE(20, 6);
    local.copy(central, 16, 14, 26);
    central.writeUInt16LE(n.length, 28);
    central.writeUInt32LE(posicao, 42);
    partes.push(local, n, d);
    indice.push(central, n);
    posicao += 30 + n.length + d.length;
  }
  const fim = Buffer.alloc(22);
  const tamanho = indice.reduce((s, b) => s + b.length, 0);
  fim.writeUInt32LE(0x06054b50, 0);
  fim.writeUInt16LE(arquivos.length, 8);
  fim.writeUInt16LE(arquivos.length, 10);
  fim.writeUInt32LE(tamanho, 12);
  fim.writeUInt32LE(posicao, 16);
  return Buffer.concat([...partes, ...indice, fim]);
}

function xlsx(abas: Array<{ nome: string; linhas: Array<Array<string | number>> }>): Buffer {
  const ns = 'xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"';
  const rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
  const celula = (v: string | number, l: number, c: number) => {
    const r = `${String.fromCharCode(65 + c)}${l + 1}`;
    return typeof v === "number" ? `<c r="${r}"><v>${v}</v></c>` : `<c r="${r}" t="inlineStr"><is><t>${v}</t></is></c>`;
  };
  return zip([
    [
      "[Content_Types].xml",
      `<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>${abas
        .map((_, i) => `<Override PartName="/xl/worksheets/sheet${i + 1}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>`)
        .join("")}</Types>`,
    ],
    [
      "_rels/.rels",
      `<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="${rel}/officeDocument" Target="xl/workbook.xml"/></Relationships>`,
    ],
    [
      "xl/workbook.xml",
      `<?xml version="1.0"?><workbook ${ns} xmlns:r="${rel}"><sheets>${abas
        .map((a, i) => `<sheet name="${a.nome}" sheetId="${i + 1}" r:id="rId${i + 1}"/>`)
        .join("")}</sheets></workbook>`,
    ],
    [
      "xl/_rels/workbook.xml.rels",
      `<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">${abas
        .map((_, i) => `<Relationship Id="rId${i + 1}" Type="${rel}/worksheet" Target="worksheets/sheet${i + 1}.xml"/>`)
        .join("")}</Relationships>`,
    ],
    ...abas.map(
      (a, i): [string, string] => [
        `xl/worksheets/sheet${i + 1}.xml`,
        `<?xml version="1.0"?><worksheet ${ns}><sheetData>${a.linhas
          .map((l, n) => `<row r="${n + 1}">${l.map((v, c) => celula(v, n, c)).join("")}</row>`)
          .join("")}</sheetData></worksheet>`,
      ],
    ),
  ]);
}

test("aprovar → extrato e atestados → planilha em paralelo, mapear, casar e classificar", async ({ page, baseURL }) => {
  test.setTimeout(60_000);
  const s = `${Date.now().toString(36).slice(-4)}${Math.random().toString(36).slice(2, 5)}`;
  const nome = `Paralela ${s} Sintética`;
  await page.setViewportSize({ width: 1500, height: 1000 });
  await entrarComoDirecao(page);
  const enviar = async (caminho: string, data: unknown) => {
    const r = await page.request.post(caminho, { data, headers: { Origin: baseURL!, "Idempotency-Key": crypto.randomUUID() } });
    expect(r.ok(), `${caminho}: ${r.status()} ${await r.text()}`).toBe(true);
    return (await r.json()) as { id: string };
  };
  const cargo = await enviar("/api/v1/cargos", { nome: `Cuidadora Paralelo ${s}` });
  const pessoa = await enviar("/api/v1/pessoas", { nome, tipo: "clt", inicio: "2026-01-05", cargo_id: cargo.id, tipo_escala: "expediente_5x2", turno: "D" });
  const perfil = (await (await page.request.get(`/api/v1/pessoas/${pessoa.id}`)).json()) as { vinculos: Array<{ id: string }> };
  await enviar(`/api/v1/vinculos/${perfil.vinculos[0]!.id}/elegibilidade`, {
    tipo: "mudanca",
    a_partir_de: "2026-01-05",
    valor: { va: true, vt: false, adiantamento: false },
    motivo: "Teste sintético",
  });
  const va = await page.request.put("/api/v1/parametros/va_dia", {
    data: { a_partir_de: "2026-01-01", valor: 2_000, motivo: "Valor sintético" },
    headers: { Origin: baseURL!, "Idempotency-Key": crypto.randomUUID() },
  });
  if (!va.ok()) expect(await va.text()).toContain("vigencia_anterior");
  const tipos = (await (await page.request.get("/api/v1/ocorrencia-tipos")).json()) as Array<{ id: string; nome: string }>;
  await enviar("/api/v1/ocorrencias", { pessoa_id: pessoa.id, tipo_id: tipos.find((t) => t.nome === "Atestado")!.id, inicio: "2026-07-14" });

  // Aprova julho e confere o extrato da ficha.
  await page.goto("/beneficios?competencia=2026-07");
  await page.getByRole("button", { name: /^(Calcular|Recalcular)$/ }).click();
  await expect(page.getByRole("button", { name: `VA de ${nome}` })).toBeVisible();
  await page.getByRole("button", { name: "Aprovar" }).click();
  await page.getByRole("dialog", { name: "Aprovar jul/2026?" }).getByRole("button", { name: "Aprovar" }).click();
  await expect(page.getByText("Aprovado.")).toBeVisible();

  await page.goto(`/pessoas/${pessoa.id}?aba=pagamentos`);
  const extrato = page.getByRole("list", { name: "Lançamentos de jul/2026" });
  await expect(extrato).toContainText("Fechamento v1");
  await expect(extrato.getByRole("button", { name: /^Estornar/ })).toHaveCount(0);
  await extrato.getByRole("button", { name: `VA de ${nome}` }).click();
  await expect(page.getByRole("dialog", { name: `Como chegou: VA de ${nome}` })).toContainText("Calculado");

  // Atestado sem documento: aparece como pendência e vai no faltando.txt do ZIP.
  await page.goto("/folha?competencia=2026-07");
  await expect(page.getByRole("region", { name: "Atestados sem documento" })).toContainText(`${nome} · 14/07`);
  const [zipado] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: "Atestados (ZIP)" }).click()]);
  expect(zipado.suggestedFilename()).toBe("atestados-2026-07.zip");

  // Planilha em paralelo: a aba do VT vem com outro nome de coluna, e há um nome que não existe.
  const planilha = xlsx([
    {
      nome: "Alimentação - Flash App",
      linhas: [
        ["Nome", "Valor base", "Faltas", "Atestados", "Extras", "Marmitas", "Depositado", "Diferença", "Resultado"],
        [nome, 100, 0, 0, 0, 0, 0, 0, 100],
        [`Ninguem ${s} Ficticio`, 100, 0, 0, 0, 0, 0, 0, 100],
      ],
    },
    { nome: "Transporte - Gvbus", linhas: [["Nome", "Valor base", "Faltas", "Atestados", "Extras", "Depositado", "Total a pagar"]] },
  ]);
  await page.goto("/beneficios?competencia=2026-07");
  await page.getByRole("link", { name: "Em paralelo" }).click();
  await expect(page.getByRole("heading", { name: "Competência em paralelo" })).toBeVisible();
  await page.getByTestId("entrada-arquivo").setInputFiles({
    name: "calculo-sintetico.xlsx",
    mimeType: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    buffer: planilha,
  });
  const colunas = page.getByRole("region", { name: "Colunas do VT" });
  await colunas.getByRole("button", { name: "Resultado: Escolher" }).click();
  await page.getByRole("option", { name: "Total a pagar" }).click();
  await expect(colunas).toHaveCount(0);

  const nomes = page.getByRole("region", { name: "Nomes da planilha" });
  await nomes.getByRole("button", { name: `Ninguem ${s} Ficticio não é funcionário` }).click();
  await expect(nomes.getByRole("button", { name: `Desfazer Ninguem ${s} Ficticio` })).toBeVisible();

  const tabela = page.getByRole("table", { name: "Diferenças de jul/2026" });
  await tabela.getByRole("checkbox", { name: `Selecionar Valor base do VA de ${nome}` }).check();
  await tabela.getByRole("checkbox", { name: `Selecionar Resultado do VA de ${nome}` }).check();
  await page.getByRole("button", { name: "Classificar (2)" }).click();
  const dlg = page.getByRole("dialog", { name: "Classificar" });
  await dlg.getByRole("button", { name: "Tipo: Escolher" }).click();
  await page.getByRole("option", { name: "Bug da planilha" }).click();
  await dlg.getByLabel("Porquê").fill("Valor sintético");
  await dlg.getByRole("button", { name: "Salvar" }).click();
  await expect(tabela.getByRole("row", { name: new RegExp(`${nome}.*Valor base.*Bug da planilha`) })).toBeVisible();
  await page.getByRole("radio", { name: "Não classificadas" }).click();
  await expect(tabela.getByRole("checkbox", { name: `Selecionar Valor base do VA de ${nome}` })).toHaveCount(0);

  const [csv] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: "CSV" }).click()]);
  expect(await readFile(await csv.path(), "utf8")).toContain("bug da planilha");
});
