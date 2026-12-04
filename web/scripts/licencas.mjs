// Gera src/assets/licencas.json com as licenças das fontes empacotadas.
// Rode `npm run licencas` depois de instalar ou atualizar um pacote @fontsource; um teste confere se está em dia.
import { readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const raiz = resolve(import.meta.dirname, "..");
const pacote = JSON.parse(readFileSync(join(raiz, "package.json"), "utf8"));
const fontes = Object.keys(pacote.dependencies).filter((n) => n.startsWith("@fontsource/") || n.startsWith("@fontsource-variable/")).sort();

const textos = {};
const itens = fontes.map((nome) => {
  const dir = join(raiz, "node_modules", nome);
  const meta = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
  const licenca = readFileSync(join(dir, "LICENSE"), "utf8").replace(/\r\n/g, "\n");
  const corte = licenca.indexOf("This Font Software is licensed");
  const id = meta.license;
  textos[id] ??= corte >= 0 ? licenca.slice(corte).trim() : licenca.trim();
  return { pacote: nome, versao: meta.version, licenca: id, copyright: (corte >= 0 ? licenca.slice(0, corte) : "").trim() };
});

writeFileSync(join(raiz, "src", "assets", "licencas.json"), `${JSON.stringify({ fontes: itens, textos }, null, 2)}\n`);
console.log(`${itens.length} fontes registradas`);
