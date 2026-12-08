// Monta o service worker a partir do modelo `sw.js`: usado pelo build (vite.config.ts) e pelo teste (src/pwa.test.ts).
// Em JavaScript puro para o vite.config.ts importá-lo com extensão (tipos em montar.d.ts).

const VERSAO = 'const VERSAO = "__VERSAO__";';
const ARQUIVOS = "const ARQUIVOS = __ARQUIVOS__;";

/** Troca as duas linhas marcadas do modelo pela versão e pela lista da casca. Falha alto se o modelo mudar de forma. */
export function montarSw(modelo, versao, arquivos) {
  for (const linha of [VERSAO, ARQUIVOS]) {
    if (modelo.split(linha).length !== 2) throw new Error(`pwa/sw.js: esperava a linha \`${linha}\` uma vez só`);
  }
  return modelo
    .replace(VERSAO, () => `const VERSAO = ${JSON.stringify(versao)};`)
    .replace(ARQUIVOS, () => `const ARQUIVOS = ${JSON.stringify(arquivos)};`);
}
