// Preferências visuais por perfil (D26; spec F0-interface-v2 §2).
// A fonte da verdade é o servidor (lib/usePreferencias.ts); o cookie `zeris-pref` é só um cache para a primeira pintura, lido por
// `public/preferencias-iniciais.js` antes do React (a casca não usa armazenamento local do navegador, D3).

export type Tema = "escuro" | "claro" | "sistema";
export type TamanhoTexto = "pequeno" | "normal" | "grande" | "maior";
export type Densidade = "confortavel" | "compacta";
export type Transparencia = "completa" | "reduzida";
export type Movimento = "sistema" | "completo" | "reduzido";

export type Preferencias = {
  tema: Tema;
  destaque_matiz: number;
  fonte: string;
  tamanho_texto: TamanhoTexto;
  densidade: Densidade;
  menu_recolhido: boolean;
  /** Clique simples num arquivo abre o painel lateral. */
  documentos_painel: boolean;
  transparencia: Transparencia;
  movimento: Movimento;
  avatar_matiz: number | null;
  avatar_simbolo: string | null;
};

export const PADRAO: Preferencias = {
  tema: "escuro",
  destaque_matiz: 184,
  fonte: "padrao",
  tamanho_texto: "normal",
  densidade: "confortavel",
  menu_recolhido: false,
  documentos_painel: true,
  transparencia: "completa",
  movimento: "sistema",
  avatar_matiz: null,
  avatar_simbolo: null,
};

/** Portfólio de fontes. `familia` é a pilha CSS; "sistema" usa a fonte do aparelho (SF no Mac/iPhone), sem baixar nada. */
export const FONTES = [
  { id: "padrao", nome: "Inter", familia: '"Inter Variable"' },
  { id: "sistema", nome: "Fonte do sistema", familia: "system-ui, -apple-system" },
  { id: "geist", nome: "Geist", familia: '"Geist Variable"' },
  { id: "jakarta", nome: "Plus Jakarta Sans", familia: '"Plus Jakarta Sans Variable"' },
  { id: "figtree", nome: "Figtree", familia: '"Figtree Variable"' },
  { id: "plex", nome: "IBM Plex Sans", familia: '"IBM Plex Sans Variable"' },
  { id: "legivel", nome: "Atkinson Hyperlegible", familia: '"Atkinson Hyperlegible Next Variable"' },
] as const;

const TEMAS: readonly Tema[] = ["escuro", "claro", "sistema"];
const TAMANHOS: readonly TamanhoTexto[] = ["pequeno", "normal", "grande", "maior"];
const DENSIDADES: readonly Densidade[] = ["confortavel", "compacta"];
const TRANSPARENCIAS: readonly Transparencia[] = ["completa", "reduzida"];
const MOVIMENTOS: readonly Movimento[] = ["sistema", "completo", "reduzido"];

function um<T extends string>(lista: readonly T[], v: unknown, padrao: T): T {
  return lista.includes(v as T) ? (v as T) : padrao;
}
function matiz(v: unknown, padrao: number): number {
  return typeof v === "number" && Number.isInteger(v) && v >= 0 && v <= 359 ? v : padrao;
}

/** Aceita qualquer coisa (servidor de outra versão, cookie antigo) e devolve preferências válidas. */
export function normalizar(bruto: Partial<Record<keyof Preferencias, unknown>> | null | undefined): Preferencias {
  const b = bruto ?? {};
  return {
    tema: um(TEMAS, b.tema, PADRAO.tema),
    destaque_matiz: matiz(b.destaque_matiz, PADRAO.destaque_matiz),
    fonte: FONTES.some((f) => f.id === b.fonte) ? (b.fonte as string) : PADRAO.fonte,
    tamanho_texto: um(TAMANHOS, b.tamanho_texto, PADRAO.tamanho_texto),
    densidade: um(DENSIDADES, b.densidade, PADRAO.densidade),
    menu_recolhido: typeof b.menu_recolhido === "boolean" ? b.menu_recolhido : PADRAO.menu_recolhido,
    documentos_painel: typeof b.documentos_painel === "boolean" ? b.documentos_painel : PADRAO.documentos_painel,
    transparencia: um(TRANSPARENCIAS, b.transparencia, PADRAO.transparencia),
    movimento: um(MOVIMENTOS, b.movimento, PADRAO.movimento),
    avatar_matiz: b.avatar_matiz === null || b.avatar_matiz === undefined ? null : matiz(b.avatar_matiz, 0),
    avatar_simbolo: typeof b.avatar_simbolo === "string" && /^[a-z0-9-]{1,40}$/.test(b.avatar_simbolo) ? b.avatar_simbolo : null,
  };
}

function midia(consulta: string): boolean {
  return globalThis.matchMedia?.(consulta).matches === true;
}

/** Valores efetivos no `<html>`: resolve "sistema" (tema e movimento) pelas preferências do aparelho. */
export function efetivos(p: Preferencias) {
  return {
    tema: p.tema === "claro" || (p.tema === "sistema" && midia("(prefers-color-scheme: light)")) ? "claro" : "escuro",
    movimento:
      p.movimento === "reduzido" || (p.movimento === "sistema" && midia("(prefers-reduced-motion: reduce)"))
        ? "reduzido"
        : "completo",
    // D27: só a escolha do perfil tira o vidro; `prefers-reduced-transparency` do sistema não (o usuário quer o
    // desfoque mesmo com a transparência do Windows desligada). Sem suporte a `backdrop-filter`, o CSS cai no sólido.
    transparencia: p.transparencia === "reduzida" ? "reduzida" : "completa",
  } as const;
}

/** Aplica no `<html>` (atributos `data-*` e o matiz). Espelhado em public/preferencias-iniciais.js. */
export function aplicar(p: Preferencias, alvo: HTMLElement = document.documentElement) {
  const e = efetivos(p);
  alvo.dataset.tema = e.tema;
  alvo.dataset.movimento = e.movimento;
  alvo.dataset.transparencia = e.transparencia;
  alvo.dataset.fonte = p.fonte;
  alvo.dataset.tamanho = p.tamanho_texto;
  alvo.dataset.densidade = p.densidade;
  alvo.style.setProperty("--matiz", String(p.destaque_matiz));
}

const COOKIE = "zeris-pref";
const UM_ANO = 365 * 24 * 60 * 60;

/** Cache das preferências num cookie curto (`chave=valor` separados por `.`), só para a primeira pintura. */
export function paraCookie(p: Preferencias): string {
  return [
    `t=${p.tema}`,
    `m=${p.destaque_matiz}`,
    `f=${p.fonte}`,
    `s=${p.tamanho_texto}`,
    `d=${p.densidade}`,
    `r=${p.transparencia}`,
    `v=${p.movimento}`,
    `c=${p.menu_recolhido ? 1 : 0}`,
    `p=${p.documentos_painel ? 1 : 0}`,
  ].join(".");
}

export function doCookie(valor: string | undefined): Preferencias {
  const campos = Object.fromEntries((valor ?? "").split(".").map((par) => par.split("=") as [string, string]));
  return normalizar({
    tema: campos.t,
    destaque_matiz: campos.m === undefined ? undefined : Number(campos.m),
    fonte: campos.f,
    tamanho_texto: campos.s,
    densidade: campos.d,
    transparencia: campos.r,
    movimento: campos.v,
    menu_recolhido: campos.c === undefined ? undefined : campos.c === "1",
    documentos_painel: campos.p === undefined ? undefined : campos.p === "1",
  });
}

export function lerCache(): Preferencias {
  const m = document.cookie.match(/(?:^|; )zeris-pref=([^;]*)/);
  return doCookie(m?.[1]);
}

export function gravarCache(p: Preferencias) {
  const seguro = globalThis.location?.protocol === "https:" ? "; Secure" : "";
  document.cookie = `${COOKIE}=${paraCookie(p)}; Path=/; Max-Age=${UM_ANO}; SameSite=Lax${seguro}`;
}

/** Iniciais para o avatar: primeira letra do primeiro e do último nome. */
export function iniciais(nome: string): string {
  const partes = nome.trim().split(/\s+/).filter(Boolean);
  if (partes.length === 0) return "?";
  const primeira = partes[0]![0] ?? "";
  const ultima = partes.length > 1 ? (partes[partes.length - 1]![0] ?? "") : "";
  return (primeira + ultima).toLocaleUpperCase("pt-BR");
}

/** Matiz estável derivado do login quando a pessoa não escolheu uma cor. */
export function matizDoLogin(login: string): number {
  let h = 0;
  for (const c of login) h = (h * 31 + c.codePointAt(0)!) % 360;
  return h;
}
