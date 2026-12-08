// Arquivos fictícios gerados na hora para os testes de documentos (ADR 0016): nenhum arquivo real entra no repositório.
// PDF escrito à mão (texto em Helvetica, N páginas), PNG com um padrão e DOCX mínimo (JSZip).
import { deflateSync } from "node:zlib";
import JSZip from "jszip";

/** PDF de `paginas` folhas A4, cada uma com um título e uma linha de texto. */
export function pdfFicticio(titulo: string, paginas = 2): Buffer {
  const objs: string[] = [];
  const kids = Array.from({ length: paginas }, (_, i) => 4 + i * 2);
  objs.push("<< /Type /Catalog /Pages 2 0 R >>");
  objs.push(`<< /Type /Pages /Kids [${kids.map((k) => `${k} 0 R`).join(" ")}] /Count ${paginas} >>`);
  objs.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>");
  for (let i = 0; i < paginas; i++) {
    const texto = `BT /F1 28 Tf 72 740 Td (${titulo}) Tj /F1 14 Tf 0 -40 Td (Pagina ${i + 1} de ${paginas} - documento ficticio para teste) Tj ET`;
    objs.push(`<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R >> >> /Contents ${5 + i * 2} 0 R >>`);
    objs.push(`<< /Length ${texto.length} >>\nstream\n${texto}\nendstream`);
  }
  let corpo = "%PDF-1.4\n";
  const offsets: number[] = [];
  objs.forEach((o, i) => {
    offsets.push(Buffer.byteLength(corpo, "latin1"));
    corpo += `${i + 1} 0 obj\n${o}\nendobj\n`;
  });
  const xref = Buffer.byteLength(corpo, "latin1");
  corpo += `xref\n0 ${objs.length + 1}\n0000000000 65535 f \n${offsets.map((o) => `${String(o).padStart(10, "0")} 00000 n \n`).join("")}`;
  corpo += `trailer\n<< /Size ${objs.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return Buffer.from(corpo, "latin1");
}

function crc32(b: Buffer): number {
  let c = ~0;
  for (const x of b) {
    c ^= x;
    for (let k = 0; k < 8; k++) c = c & 1 ? (c >>> 1) ^ 0xedb88320 : c >>> 1;
  }
  return ~c >>> 0;
}

function bloco(tipo: string, dados: Buffer): Buffer {
  const t = Buffer.from(tipo, "ascii");
  const tam = Buffer.alloc(4);
  tam.writeUInt32BE(dados.length);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(Buffer.concat([t, dados])));
  return Buffer.concat([tam, t, dados, crc]);
}

/** PNG retrato (mais alto que largo, como uma foto de atestado): fundo claro, faixas e um retângulo escuro no topo. */
export function pngFicticio(largura = 600, altura = 800): Buffer {
  const linhas: Buffer[] = [];
  for (let y = 0; y < altura; y++) {
    const l = Buffer.alloc(1 + largura * 3);
    for (let x = 0; x < largura; x++) {
      const topo = y < altura / 6 && x > largura / 10 && x < (largura * 9) / 10;
      const faixa = Math.floor(y / 40) % 2 === 0;
      const [r, g, b] = topo ? [30, 60, 90] : faixa ? [240, 238, 230] : [225, 222, 212];
      l[1 + x * 3] = r;
      l[2 + x * 3] = g;
      l[3 + x * 3] = b;
    }
    linhas.push(l);
  }
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(largura, 0);
  ihdr.writeUInt32BE(altura, 4);
  ihdr[8] = 8;
  ihdr[9] = 2;
  const assinatura = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  return Buffer.concat([assinatura, bloco("IHDR", ihdr), bloco("IDAT", deflateSync(Buffer.concat(linhas))), bloco("IEND", Buffer.alloc(0))]);
}

/** DOCX mínimo com um título e dois parágrafos. */
export async function docxFicticio(titulo: string): Promise<Buffer> {
  const zip = new JSZip();
  zip.file(
    "[Content_Types].xml",
    `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>`,
  );
  zip.file(
    "_rels/.rels",
    `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>`,
  );
  const p = (t: string, tam = 24, negrito = false) =>
    `<w:p><w:r><w:rPr>${negrito ? "<w:b/>" : ""}<w:sz w:val="${tam}"/></w:rPr><w:t xml:space="preserve">${t}</w:t></w:r></w:p>`;
  zip.file(
    "word/document.xml",
    `<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>${p(titulo, 40, true)}${p("Declaração fictícia gerada para teste. Nenhum dado real.")}${p("Assinatura: Pessoa Fictícia de Exemplo")}<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/></w:sectPr></w:body></w:document>`,
  );
  return zip.generateAsync({ type: "nodebuffer" });
}
