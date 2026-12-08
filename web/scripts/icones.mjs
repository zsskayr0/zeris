// Gera os ícones da PWA (public/icones/) a partir da marca provisória: o bonequinho de src/componentes/marca/Marca.tsx
// no quadrado da cor de destaque, como o favicon.svg. Rode de novo se a marca mudar:
//   node scripts/icones.mjs            (Chromium do Playwright)
//   ZERIS_PW_CANAL=msedge node scripts/icones.mjs
//   node scripts/icones.mjs atalho-atestado-96.png   (só os nomes dados)
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";

const raiz = fileURLToPath(new URL("..", import.meta.url));
const destino = `${raiz}public/icones`;
mkdirSync(destino, { recursive: true });

// Os caminhos vêm do próprio componente da marca, para não divergirem.
const marca = readFileSync(`${raiz}src/componentes/marca/Marca.tsx`, "utf8");
const partes = [...marca.matchAll(/"(M [^"]+Z)"/g)].map((m) => m[1]);
if (partes.length !== 2) throw new Error("não achei as duas partes da marca em Marca.tsx");

const DESTAQUE = "#3fb0b8"; // a mesma do favicon.svg (destaque padrão do tema escuro)
const TINTA = "#000000";

/** Bonequinho num quadrado de lado `lado`; `escala` é a fração do lado ocupada pelo desenho (64×64). */
function svg({ lado, raio, escala }) {
  const s = (lado * escala) / 64;
  const d = (lado - 64 * s) / 2;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${lado}" height="${lado}" viewBox="0 0 ${lado} ${lado}">
    <rect width="${lado}" height="${lado}" rx="${raio}" fill="${DESTAQUE}"/>
    <g transform="translate(${d} ${d}) scale(${s})" fill="${TINTA}">${partes.map((p) => `<path d="${p}"/>`).join("")}</g>
  </svg>`;
}

/** Atalho "Agora": relógio (desenho do lucide "clock-3", ISC) no mesmo quadrado. */
function svgAgora(lado) {
  const s = (lado * 0.56) / 24;
  const d = (lado - 24 * s) / 2;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${lado}" height="${lado}" viewBox="0 0 ${lado} ${lado}">
    <rect width="${lado}" height="${lado}" rx="${lado * 0.22}" fill="${DESTAQUE}"/>
    <g transform="translate(${d} ${d}) scale(${s})" fill="none" stroke="${TINTA}" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
      <circle cx="12" cy="12" r="10"/><path d="M12 6v6h4.5"/>
    </g>
  </svg>`;
}

/** Atalho "Atestado": câmera (desenho do lucide "camera", ISC) no mesmo quadrado. */
function svgAtestado(lado) {
  const s = (lado * 0.56) / 24;
  const d = (lado - 24 * s) / 2;
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${lado}" height="${lado}" viewBox="0 0 ${lado} ${lado}">
    <rect width="${lado}" height="${lado}" rx="${lado * 0.22}" fill="${DESTAQUE}"/>
    <g transform="translate(${d} ${d}) scale(${s})" fill="none" stroke="${TINTA}" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
      <path d="M14.5 4h-5L7 7H4a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2V9a2 2 0 0 0-2-2h-3l-2.5-3z"/><circle cx="12" cy="13" r="3"/>
    </g>
  </svg>`;
}

const ICONES = [
  // "any": quadrado arredondado, como o selo da casca.
  ["icone-192.png", svg({ lado: 192, raio: 42, escala: 0.62 })],
  ["icone-512.png", svg({ lado: 512, raio: 112, escala: 0.62 })],
  // "maskable": fundo cheio; o desenho cabe na zona segura (círculo de 80% do lado).
  ["icone-mascaravel-512.png", svg({ lado: 512, raio: 0, escala: 0.5 })],
  // iOS arredonda sozinho.
  ["apple-touch-icon.png", svg({ lado: 180, raio: 0, escala: 0.6 })],
  ["atalho-agora-96.png", svgAgora(96)],
  ["atalho-atestado-96.png", svgAtestado(96)],
];
const so = process.argv.slice(2);

const navegador = await chromium.launch(process.env.ZERIS_PW_CANAL ? { channel: process.env.ZERIS_PW_CANAL } : {});
const pagina = await navegador.newPage();
for (const [nome, fonte] of ICONES.filter(([n]) => so.length === 0 || so.includes(n))) {
  const lado = Number(/width="(\d+)"/.exec(fonte)[1]);
  await pagina.setViewportSize({ width: lado, height: lado });
  await pagina.setContent(`<html><body style="margin:0;background:transparent">${fonte}</body></html>`);
  writeFileSync(`${destino}/${nome}`, await pagina.screenshot({ omitBackground: true, clip: { x: 0, y: 0, width: lado, height: lado } }));
  console.log("ícone", nome);
}
if (so.length === 0) writeFileSync(`${destino}/icone.svg`, svg({ lado: 512, raio: 112, escala: 0.62 }));
await navegador.close();
