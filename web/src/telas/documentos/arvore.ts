// A organização do explorador: Home › Departamento › Equipe › Funcionário. Vale o departamento e a equipe de hoje; quem não
// tem cai em "Sem departamento" / "Sem equipe". Documento sem pessoa (e a fila a classificar) fica solto na Home.
import type { DocumentoVista } from "@/api/documentos";
import type { PessoaLinha } from "@/api/pessoas";

export const SEM = "sem";

export type Caminho = { dep?: string | undefined; eq?: string | undefined; pessoa?: string | undefined };
export type Pasta = { chave: string; nome: string; tipo: "departamento" | "equipe" | "pessoa"; destino: Caminho; documentos: number };

const depDe = (p: PessoaLinha) => p.departamento?.id ?? SEM;
const eqDe = (p: PessoaLinha) => p.equipe?.id ?? SEM;

/** As pessoas que estão dentro da pasta. */
export const pessoasEm = (pessoas: PessoaLinha[], c: Caminho) =>
  pessoas.filter((p) => (!c.pessoa || p.id === c.pessoa) && (!c.dep || depDe(p) === c.dep) && (!c.eq || eqDe(p) === c.eq));

/** Documentos dentro da pasta, contando as subpastas (na Home, todos). */
export function documentosEm(docs: DocumentoVista[], pessoas: PessoaLinha[], c: Caminho) {
  if (!c.dep && !c.eq && !c.pessoa) return docs;
  const ids = new Set(pessoasEm(pessoas, c).map((p) => p.id));
  return docs.filter((d) => d.pessoa_id && ids.has(d.pessoa_id));
}

/** As subpastas do nível: em ordem de nome, com os "Sem …" no fim. */
export function subpastas(pessoas: PessoaLinha[], docs: DocumentoVista[], c: Caminho): Pasta[] {
  if (c.pessoa) return [];
  const porPessoa = new Map<string, number>();
  for (const d of docs) if (d.pessoa_id) porPessoa.set(d.pessoa_id, (porPessoa.get(d.pessoa_id) ?? 0) + 1);
  const m = new Map<string, Pasta>();
  for (const p of pessoasEm(pessoas, c)) {
    const [chave, nome, tipo, destino] = !c.dep
      ? ([depDe(p), p.departamento?.nome ?? "Sem departamento", "departamento", { dep: depDe(p) }] as const)
      : !c.eq
        ? ([eqDe(p), p.equipe ? `Equipe ${p.equipe.codigo}` : "Sem equipe", "equipe", { dep: c.dep, eq: eqDe(p) }] as const)
        : ([p.id, p.nome, "pessoa", { dep: c.dep, eq: c.eq, pessoa: p.id }] as const);
    const pasta = m.get(chave) ?? { chave, nome, tipo, destino, documentos: 0 };
    pasta.documentos += porPessoa.get(p.id) ?? 0;
    m.set(chave, pasta);
  }
  return [...m.values()].sort((a, b) => Number(a.chave === SEM) - Number(b.chave === SEM) || a.nome.localeCompare(b.nome, "pt-BR", { numeric: true }));
}

/** Os degraus até a pasta, para o caminho no topo. */
export function trilha(pessoas: PessoaLinha[], c: Caminho): { nome: string; destino: Caminho }[] {
  const r: { nome: string; destino: Caminho }[] = [{ nome: "Home", destino: {} }];
  const achada = c.pessoa ? pessoas.find((p) => p.id === c.pessoa) : undefined;
  if (c.dep) r.push({ nome: c.dep === SEM ? "Sem departamento" : (pessoas.find((p) => p.departamento?.id === c.dep)?.departamento?.nome ?? "Departamento"), destino: { dep: c.dep } });
  if (c.eq) {
    const codigo = pessoas.find((p) => p.equipe?.id === c.eq)?.equipe?.codigo;
    r.push({ nome: c.eq === SEM ? "Sem equipe" : codigo ? `Equipe ${codigo}` : "Equipe", destino: { dep: c.dep, eq: c.eq } });
  }
  if (c.pessoa) r.push({ nome: achada?.nome ?? "Funcionário", destino: c });
  return r;
}
