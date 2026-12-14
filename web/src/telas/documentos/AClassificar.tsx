// "A classificar" (F1, fatia 3; ZERIS-FRONTEND §6.2): fila à esquerda (virtualizada, agrupada pela origem), prévia grande
// e formulário com as sugestões do servidor já preenchidas e marcadas "sugerido". Enter classifica; Alt+P pula;
// Alt+X marca "fora de escopo". O próximo documento (sugestões e bytes) já vem pré-carregado. Meta: < 10 s por documento.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { CircleCheck, Copy, Inbox, SkipForward, Sparkles, Trash2 } from "lucide-react";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { desfazerClassificacao } from "@/api/importarDocumentos";
import {
  aplicarSelecionados,
  chavesFila,
  classificar,
  consultaArquivo,
  consultaFila,
  consultaSugestoes,
  descartarDuplicata,
  type DocumentoVista,
  foraDeEscopo,
  type LigacaoClassificacao,
  manterDuplicata,
  type ResultadoItem,
} from "@/api/documentos";
import { consultaCategorias, consultaTiposOcorrencia } from "@/api/ficha";
import { EscolhaPessoa, type PessoaEscolhivel, usePessoasEscolhiveis } from "@/componentes/documentos/EscolhaPessoa";
import { Previa } from "@/componentes/documentos/Previa";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { CampoData } from "@/componentes/ui/data";
import { Seletor } from "@/componentes/ui/seletor";
import { type DataIso, formatarDataCurta, hoje as hojeNaCasa } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { SugestoesDaPasta } from "./SugestoesDaPasta";

const atual = (d: DocumentoVista) => d.versoes.find((v) => !v.derivado && v.n === Math.max(...d.versoes.filter((x) => !x.derivado).map((x) => x.n))) ?? d.versoes.at(-1)!;
const nomeDoc = (d: DocumentoVista) => d.versoes.find((v) => v.nome_original)?.nome_original ?? d.titulo;

/** Pré-carrega as sugestões e os bytes de um documento (o "próximo" da fila). */
export function usePreCarregar(d: DocumentoVista | undefined) {
  const qc = useQueryClient();
  useEffect(() => {
    if (!d) return;
    void qc.prefetchQuery(consultaSugestoes(d.id));
    const v = atual(d);
    void qc.prefetchQuery(consultaArquivo(d.id, v.n));
  }, [d, qc]);
}

function Sugerido({ ativo }: { ativo: boolean }) {
  if (!ativo) return null;
  return (
    <span className="inline-flex items-center gap-1 rounded-full bg-primaria-fundo px-2 py-0.5 text-xs font-semibold text-primaria">
      <Sparkles aria-hidden className="size-3" />
      sugerido
    </span>
  );
}

function Rotulo({ children, sugerido }: { children: ReactNode; sugerido: boolean }) {
  return (
    <span className="flex items-center gap-2 text-sm font-semibold">
      {children}
      <Sugerido ativo={sugerido} />
    </span>
  );
}

type LinhaFila = { tipo: "grupo"; grupo: string; total: number } | { tipo: "doc"; doc: DocumentoVista };

/** Fila virtualizada: só as linhas à vista existem no DOM (a casa pode importar centenas de uma vez). */
function Fila({
  linhas,
  atualId,
  selecionados,
  aoAbrir,
  aoMarcar,
  aoMarcarPasta,
  aoSugerir,
}: {
  aoMarcarPasta: (grupo: string, marcado: boolean) => void;
  aoSugerir: (grupo: string) => void;
  linhas: LinhaFila[];
  atualId: string | null;
  selecionados: Set<string>;
  aoAbrir: (id: string) => void;
  aoMarcar: (id: string, marcado: boolean) => void;
}) {
  const caixa = useRef<HTMLDivElement>(null);
  const v = useVirtualizer({
    count: linhas.length,
    getScrollElement: () => caixa.current,
    estimateSize: (i) => (linhas[i]!.tipo === "grupo" ? 64 : 60),
    overscan: 8,
    initialRect: { width: 320, height: 640 },
  });
  return (
    <div ref={caixa} className="min-h-0 flex-1 overflow-y-auto">
      <ul aria-label="Fila" className="relative w-full" style={{ height: v.getTotalSize() }}>
        {v.getVirtualItems().map((it) => {
          const l = linhas[it.index]!;
          return (
            <li key={it.key} className="absolute inset-x-0 top-0" style={{ transform: `translateY(${it.start}px)`, height: it.size }}>
              {l.tipo === "grupo" ? (
                <div className="flex h-full flex-col justify-end gap-0.5 px-2 pb-1">
                  <label className="flex min-w-0 items-center gap-2 text-xs font-semibold tracking-wide text-texto-fraco uppercase">
                    <input
                      type="checkbox"
                      aria-label={`Selecionar a pasta ${l.grupo}`}
                      checked={linhas.every((x) => x.tipo !== "doc" || x.doc.grupo_origem !== l.grupo || selecionados.has(x.doc.id))}
                      onChange={(e) => aoMarcarPasta(l.grupo, e.target.checked)}
                      className="size-4 shrink-0 accent-primaria"
                    />
                    <span className="min-w-0 flex-1 truncate">{l.grupo}</span>
                    <span>{l.total}</span>
                  </label>
                  <button type="button" onClick={() => aoSugerir(l.grupo)} className="self-start text-sm font-semibold text-primaria hover:underline">
                    Aceitar sugestões
                  </button>
                </div>
              ) : (
                <div
                  className={cn(
                    "flex h-full items-center gap-2 rounded-xl px-2 transition-colors",
                    l.doc.id === atualId ? "bg-primaria-fundo" : "hover:bg-texto/6",
                  )}
                >
                  <input
                    type="checkbox"
                    aria-label={`Selecionar ${nomeDoc(l.doc)}`}
                    checked={selecionados.has(l.doc.id)}
                    onChange={(e) => aoMarcar(l.doc.id, e.target.checked)}
                    className="size-4 shrink-0 accent-primaria"
                  />
                  <button
                    type="button"
                    onClick={() => aoAbrir(l.doc.id)}
                    aria-current={l.doc.id === atualId ? "true" : undefined}
                    className="flex min-w-0 flex-1 flex-col items-start text-left"
                  >
                    <span className="w-full truncate text-sm font-medium">{nomeDoc(l.doc)}</span>
                    <span className="w-full truncate text-xs text-texto-fraco">
                      {l.doc.paginas.length > 1 ? `${l.doc.paginas.length} páginas · ` : ""}
                      {l.doc.caminho_origem ?? formatarDataCurta(l.doc.criado_em.slice(0, 10))}
                      {l.doc.duplicata_de.length > 0 && !l.doc.duplicata_mantida ? " · duplicata" : ""}
                    </span>
                  </button>
                </div>
              )}
            </li>
          );
        })}
      </ul>
    </div>
  );
}

/** Opções de pessoa: as sugeridas primeiro (mesmo desligadas), depois a equipe atual. */
function opcoesPessoa(equipe: PessoaEscolhivel[], sugeridas: { pessoa_id: string; nome: string; escalada_recente: boolean }[]): PessoaEscolhivel[] {
  const vistas = new Set<string>();
  const r: PessoaEscolhivel[] = [];
  for (const s of sugeridas) {
    vistas.add(s.pessoa_id);
    r.push({ id: s.pessoa_id, nome: s.nome, escalada: true });
  }
  for (const p of equipe) if (!vistas.has(p.id)) r.push({ ...p, escalada: false });
  return r;
}

type Ligacao = "nenhuma" | "nova" | `oc:${string}`;

/** O formulário de um documento: começa com as sugestões; Enter classifica. */
function Formulario({
  doc,
  equipe,
  aoClassificado,
  aoPular,
  aoForaDeEscopo,
  foco,
}: {
  doc: DocumentoVista;
  equipe: PessoaEscolhivel[];
  /** Muda quando a pessoa abre um item da fila: o foco volta ao Classificar (Enter classifica). */
  foco: number;
  aoClassificado: () => void;
  aoPular: () => void;
  aoForaDeEscopo: () => void;
}) {
  const qc = useQueryClient();
  const sug = useQuery(consultaSugestoes(doc.id));
  const { data: categorias = [] } = useQuery(consultaCategorias);
  const { data: tipos = [] } = useQuery(consultaTiposOcorrencia);
  const s = sug.data;
  const [pessoa, setPessoa] = useState<string | null>(null);
  const [categoria, setCategoria] = useState<string | null>(null);
  const [data, setData] = useState<DataIso | null>(null);
  const [validade, setValidade] = useState<DataIso | null>(null);
  const [ligacao, setLigacao] = useState<Ligacao | null>(null);
  const [fim, setFim] = useState<DataIso | null>(null);
  const botao = useRef<HTMLButtonElement>(null);

  // Valores efetivos: o que a pessoa escolheu ou, enquanto não escolheu, a sugestão.
  const pessoaSug = s?.pessoas[0]?.pessoa_id ?? "";
  const pessoaEf = pessoa ?? pessoaSug;
  const ocorr = useQuery({ ...consultaSugestoes(doc.id, pessoaEf || undefined), enabled: !!pessoaEf && pessoaEf !== pessoaSug });
  const ocorrencias = (pessoaEf && pessoaEf !== pessoaSug ? ocorr.data?.ocorrencias : s?.ocorrencias) ?? [];
  const categoriaSug = s?.categoria?.categoria_id ?? "";
  const categoriaEf = categoria ?? categoriaSug;
  const dataSug = s?.data.data ?? doc.data_sugerida ?? null;
  const dataEf = data ?? dataSug;
  const ligacaoSug: Ligacao = ocorrencias[0] ? `oc:${ocorrencias[0].ocorrencia_id}` : "nenhuma";
  const ligacaoEf = ligacao ?? ligacaoSug;
  const cat = categorias.find((c) => c.id === categoriaEf);
  const tipoAtestado = tipos.find((t) => t.ativo && t.nome.toLowerCase() === "atestado");

  useEffect(() => {
    if (s) botao.current?.focus({ preventScroll: true });
  }, [s, foco]);

  const enviar = useMutation({
    mutationFn: () => {
      const lig: LigacaoClassificacao =
        ligacaoEf === "nenhuma"
          ? { tipo: "nenhuma" }
          : ligacaoEf === "nova"
            ? { tipo: "nova_ocorrencia", tipo_id: tipoAtestado!.id, inicio: dataEf!, fim: fim ?? dataEf }
            : { tipo: "ocorrencia", ocorrencia_id: ligacaoEf.slice(3) };
      return classificar(doc.id, {
        versao: doc.versao,
        pessoa_id: pessoaEf,
        categoria_id: categoriaEf,
        data_referencia: dataEf,
        valido_ate: cat?.exige_validade ? validade : null,
        ligacao: lig,
      });
    },
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: chavesFila.total });
      aoClassificado();
    },
  });

  const falta = !pessoaEf ? "Escolha a pessoa." : !categoriaEf ? "Escolha a categoria." : cat?.exige_validade && !validade ? "Esta categoria pede a validade." : ligacaoEf === "nova" && !dataEf ? "O atestado precisa da data." : null;
  const [tentou, setTentou] = useState(false);
  const tentar = () => {
    setTentou(true);
    if (!falta && !enviar.isPending) enviar.mutate();
  };

  // Atalhos: Enter classifica (fora de botões, que já respondem ao Enter, e com nenhuma lista aberta).
  const tentarRef = useRef(tentar);
  tentarRef.current = tentar;
  useEffect(() => {
    function tecla(e: KeyboardEvent) {
      if (e.defaultPrevented) return;
      if (e.altKey && e.code === "KeyP") {
        e.preventDefault();
        aoPular();
      } else if (e.altKey && e.code === "KeyX") {
        e.preventDefault();
        aoForaDeEscopo();
      } else if (e.key === "Enter" && !e.altKey && !e.ctrlKey && !e.shiftKey) {
        const alvo = e.target as HTMLElement | null;
        if (alvo?.closest("button, a, [role=listbox], [role=dialog], [role=grid], textarea")) return;
        if (document.querySelector("[role=listbox]")) return;
        e.preventDefault();
        tentarRef.current();
      }
    }
    window.addEventListener("keydown", tecla);
    return () => window.removeEventListener("keydown", tecla);
  }, [aoPular, aoForaDeEscopo]);

  const opcoesCat = useMemo(
    () => [{ valor: "", rotulo: "Escolha a categoria" }, ...categorias.filter((c) => c.ativa).map((c) => ({ valor: c.id, rotulo: c.nome }))],
    [categorias],
  );
  const pessoas = useMemo(() => opcoesPessoa(equipe, s?.pessoas ?? []), [equipe, s?.pessoas]);

  if (sug.isPending) return <div aria-busy="true" aria-label="Carregando sugestões" className="h-80 animate-pulse rounded-2xl bg-texto/6" />;

  const opcoesLigacao: { valor: Ligacao; rotulo: string }[] = [
    { valor: "nenhuma", rotulo: "Nenhuma" },
    ...ocorrencias.map((o) => ({
      valor: `oc:${o.ocorrencia_id}` as Ligacao,
      rotulo: `${o.tipo_nome} ${formatarDataCurta(o.inicio).slice(0, 5)}${o.fim && o.fim !== o.inicio ? ` a ${formatarDataCurta(o.fim).slice(0, 5)}` : ""}`,
    })),
    ...(tipoAtestado ? [{ valor: "nova" as Ligacao, rotulo: "Lançar atestado" }] : []),
  ];

  return (
    <div className="flex flex-col gap-4">
      {doc.duplicata_de.length > 0 && !doc.duplicata_mantida && <AvisoDuplicata doc={doc} aoResolvido={aoClassificado} />}
      <div className="flex flex-col gap-2">
        <Rotulo sugerido={!!pessoaSug && pessoaEf === pessoaSug}>Pessoa</Rotulo>
        <EscolhaPessoa pessoas={pessoas} valor={pessoaEf} aoMudar={setPessoa} max={4} />
      </div>
      <div className="grid gap-4 sm:grid-cols-2">
        <div className="flex flex-col gap-2">
          <Rotulo sugerido={!!categoriaSug && categoriaEf === categoriaSug}>Categoria</Rotulo>
          <Seletor rotulo="Categoria" opcoes={opcoesCat} valor={categoriaEf} aoMudar={setCategoria} />
        </div>
        <div className="flex flex-col gap-2">
          <Rotulo sugerido={!!dataSug && dataEf === dataSug}>Data do documento</Rotulo>
          <CampoData rotulo="Data do documento" ocultarRotulo valor={dataEf} aoMudar={setData} />
        </div>
        {cat?.exige_validade && (
          <div className="flex flex-col gap-2">
            <Rotulo sugerido={false}>Válido até</Rotulo>
            <CampoData rotulo="Válido até" ocultarRotulo valor={validade} aoMudar={setValidade} />
          </div>
        )}
      </div>
      <div className="flex flex-col gap-2">
        <Rotulo sugerido={ligacaoEf === ligacaoSug && ligacaoSug !== "nenhuma"}>Ligar a</Rotulo>
        <div role="radiogroup" aria-label="Ligar a" className="flex flex-wrap gap-2">
          {opcoesLigacao.map((o) => (
            <button
              key={o.valor}
              type="button"
              role="radio"
              aria-checked={ligacaoEf === o.valor}
              onClick={() => setLigacao(o.valor)}
              className={cn(
                "h-9 rounded-xl px-3 text-sm font-medium transition-colors",
                ligacaoEf === o.valor ? "bg-primaria text-sobre-primaria" : "bg-texto/8 hover:bg-texto/12",
              )}
            >
              {o.rotulo}
            </button>
          ))}
        </div>
        {ligacaoEf === "nova" && (
          <div className="max-w-xs">
            <CampoData rotulo="Atestado até" valor={fim ?? dataEf} aoMudar={setFim} />
          </div>
        )}
      </div>
      {tentou && falta && <p className="text-sm text-perigo">{falta}</p>}
      {enviar.error && <Aviso tom="perigo">{mensagemDeErro(enviar.error)}</Aviso>}
      <div className="flex flex-wrap items-center gap-2">
        <Botao ref={botao} carregando={enviar.isPending} onClick={tentar} aria-keyshortcuts="Enter">
          <CircleCheck aria-hidden className="size-4" />
          Classificar
        </Botao>
        <Botao variante="secundaria" onClick={aoPular} aria-keyshortcuts="Alt+P">
          <SkipForward aria-hidden className="size-4" />
          Pular
        </Botao>
        <Botao variante="fantasma" onClick={aoForaDeEscopo} aria-keyshortcuts="Alt+X">
          <Inbox aria-hidden className="size-4" />
          Fora de escopo
        </Botao>
      </div>
    </div>
  );
}

/** Duplicata: ver o existente, descartar este ou manter mesmo assim. */
function AvisoDuplicata({ doc, aoResolvido }: { doc: DocumentoVista; aoResolvido: () => void }) {
  const qc = useQueryClient();
  const [vendo, setVendo] = useState(false);
  const existente = doc.duplicata_de[0]!;
  const acao = useMutation({
    mutationFn: (a: "descartar" | "manter") => (a === "descartar" ? descartarDuplicata(doc.id, doc.versao) : manterDuplicata(doc.id, doc.versao)),
    onSuccess: (_r, a) => {
      void qc.invalidateQueries({ queryKey: ["documentos"] });
      if (a === "descartar") aoResolvido();
    },
  });
  return (
    <Aviso tom="aviso" titulo="Este arquivo já está guardado">
      <p className="text-sm">
        {existente.titulo} · {existente.categoria_nome}
        {existente.pessoa_nome ? ` · ${existente.pessoa_nome}` : ""}
      </p>
      <div className="flex flex-wrap gap-2 pt-1">
        <Botao tamanho="pequeno" variante="secundaria" onClick={() => setVendo((v) => !v)}>
          <Copy aria-hidden className="size-4" />
          {vendo ? "Esconder o existente" : "Ver o existente"}
        </Botao>
        <Botao tamanho="pequeno" variante="secundaria" carregando={acao.isPending && acao.variables === "descartar"} onClick={() => acao.mutate("descartar")}>
          <Trash2 aria-hidden className="size-4" />
          Descartar este
        </Botao>
        <Botao tamanho="pequeno" variante="fantasma" onClick={() => acao.mutate("manter")}>
          Manter mesmo assim
        </Botao>
      </div>
      {acao.error && <p className="text-sm text-perigo">{mensagemDeErro(acao.error)}</p>}
      {vendo && <PreviaExistente id={existente.documento_id} nome={existente.titulo} />}
    </Aviso>
  );
}

function PreviaExistente({ id, nome }: { id: string; nome: string }) {
  const { data } = useQuery({ queryKey: chavesFila.documento(id), queryFn: () => import("@/api/documentos").then((m) => m.lerDocumento(id)) });
  if (!data) return <div aria-busy="true" className="h-40 animate-pulse rounded-xl bg-texto/6" />;
  const v = atual(data);
  return <Previa documentoId={id} versao={v.n} mime={v.mime} nome={nome} className="h-80" />;
}

/** Seleção múltipla: mesma pessoa e/ou categoria para vários, com o resultado por item. */
function AplicarSelecionados({ ids, equipe, aoFeito }: { ids: string[]; equipe: PessoaEscolhivel[]; aoFeito: (r: ResultadoItem[]) => void }) {
  const qc = useQueryClient();
  const { data: categorias = [] } = useQuery(consultaCategorias);
  const [pessoa, setPessoa] = useState("");
  const [categoria, setCategoria] = useState("");
  const [falhas, setFalhas] = useState<ResultadoItem[]>([]);
  const aplicar = useMutation({
    mutationFn: () => aplicarSelecionados(ids, { pessoa_id: pessoa || null, categoria_id: categoria || null }),
    onSuccess: (r) => {
      setFalhas(r.filter((x) => !x.ok));
      void qc.invalidateQueries({ queryKey: ["documentos"] });
      aoFeito(r);
    },
  });
  const opcoesPessoas = useMemo(() => [{ valor: "", rotulo: "Mesma pessoa (opcional)" }, ...equipe.map((p) => ({ valor: p.id, rotulo: p.nome }))], [equipe]);
  const opcoesCat = useMemo(
    () => [{ valor: "", rotulo: "Mesma categoria (opcional)" }, ...categorias.filter((c) => c.ativa).map((c) => ({ valor: c.id, rotulo: c.nome }))],
    [categorias],
  );
  return (
    <section aria-label="Aplicar a selecionados" className="flex flex-col gap-3 rounded-2xl bg-superficie p-4 shadow-suave">
      <p className="font-semibold">
        {ids.length} {ids.length === 1 ? "selecionado" : "selecionados"}
      </p>
      <div className="grid gap-2 sm:grid-cols-2">
        <Seletor rotulo="Pessoa para os selecionados" opcoes={opcoesPessoas} valor={pessoa} aoMudar={setPessoa} busca />
        <Seletor rotulo="Categoria para os selecionados" opcoes={opcoesCat} valor={categoria} aoMudar={setCategoria} />
      </div>
      <div>
        <Botao tamanho="pequeno" disabled={!pessoa && !categoria} carregando={aplicar.isPending} onClick={() => aplicar.mutate()}>
          Aplicar a selecionados
        </Botao>
      </div>
      {aplicar.error && <Aviso tom="perigo">{mensagemDeErro(aplicar.error)}</Aviso>}
      {falhas.length > 0 && (
        <Aviso tom="aviso" titulo={`${falhas.length} não mudaram`}>
          <ul className="text-sm">
            {falhas.map((f) => (
              <li key={f.id}>{f.erro ?? "Não foi possível aplicar."}</li>
            ))}
          </ul>
        </Aviso>
      )}
    </section>
  );
}

export function TelaAClassificar() {
  const qc = useQueryClient();
  const fila = useQuery(consultaFila);
  const { pessoas: equipe } = usePessoasEscolhiveis(hojeNaCasa());
  const [feitos, setFeitos] = useState<Set<string>>(() => new Set());
  const [pulados, setPulados] = useState<string[]>([]);
  const [atualId, setAtualId] = useState<string | null>(null);
  const [selecionados, setSelecionados] = useState<Set<string>>(() => new Set());
  const [erro, setErro] = useState<string | null>(null);
  const [foco, setFoco] = useState(0);
  const [pastaSugerida, setPastaSugerida] = useState<string | null>(null);
  const avisar = useAvisar();

  // A fila na ordem do servidor, sem o que já saiu nesta sessão; os pulados vão para o fim.
  const docs = useMemo(() => {
    const vivos = (fila.data?.itens ?? []).filter((d) => !feitos.has(d.id));
    return [...vivos.filter((d) => !pulados.includes(d.id)), ...pulados.map((id) => vivos.find((d) => d.id === id)).filter((d): d is DocumentoVista => !!d)];
  }, [fila.data, feitos, pulados]);
  const doc = docs.find((d) => d.id === atualId) ?? docs[0];
  const proximo = docs[docs.indexOf(doc!) + 1];
  usePreCarregar(proximo);

  const linhas = useMemo(() => {
    const porGrupo = new Map<string, DocumentoVista[]>();
    for (const d of docs) porGrupo.set(d.grupo_origem, [...(porGrupo.get(d.grupo_origem) ?? []), d]);
    return [...porGrupo].flatMap(([grupo, ds]): LinhaFila[] => [{ tipo: "grupo", grupo, total: ds.length }, ...ds.map((d) => ({ tipo: "doc" as const, doc: d }))]);
  }, [docs]);

  const total = (fila.data?.total ?? 0) + 0;
  const feitosN = feitos.size;
  const avancar = (id: string) => {
    setFeitos((f) => new Set(f).add(id));
    setSelecionados((s) => {
      const n = new Set(s);
      n.delete(id);
      return n;
    });
    setAtualId(proximo?.id ?? null);
    void qc.invalidateQueries({ queryKey: chavesFila.total });
  };
  const pular = () => {
    if (!doc) return;
    setPulados((p) => [...p.filter((x) => x !== doc.id), doc.id]);
    setAtualId(proximo?.id ?? null);
  };
  /** Tira da fila o que ficou classificado e oferece desfazer o lote inteiro. */
  const emMassa = (r: ResultadoItem[]) => {
    const ok = r.filter((x) => x.ok && x.estado === "ativo").map((x) => x.id);
    setFeitos((f) => new Set([...f, ...ok]));
    setSelecionados(new Set());
    void qc.invalidateQueries({ queryKey: chavesFila.total });
    // Quem mudou traz o lote, mesmo que continue na fila (sugestão só de pessoa, por exemplo).
    const lote = r.find((x) => x.lote_id)?.lote_id;
    const mudaram = r.filter((x) => x.lote_id).length;
    if (!ok.length && !mudaram) return;
    const texto = ok.length ? (ok.length === 1 ? "1 documento classificado." : `${ok.length} documentos classificados.`) : `${mudaram} atualizados.`;
    avisar(texto, "sucesso", {
      acao: lote
        ? {
            rotulo: "Desfazer",
            aoClicar: () =>
              void desfazerClassificacao(lote).then(
                () => {
                  setFeitos((f) => new Set([...f].filter((id) => !ok.includes(id))));
                  void qc.invalidateQueries({ queryKey: ["documentos"] });
                  avisar("Desfeito.");
                },
                (e) => avisar(mensagemDeErro(e) ?? "Não foi possível desfazer.", "perigo"),
              ),
          }
        : undefined,
    });
  };

  // Alt+↓ / Alt+↑ andam na fila sem classificar (Enter classifica, Alt+P pula).
  const mover = useRef<(n: number) => void>(() => {});
  mover.current = (n: number) => {
    const alvo = docs[docs.indexOf(doc!) + n];
    if (!alvo) return;
    setAtualId(alvo.id);
    setFoco((x) => x + 1);
  };
  useEffect(() => {
    function tecla(e: KeyboardEvent) {
      if (!e.altKey || (e.key !== "ArrowDown" && e.key !== "ArrowUp")) return;
      e.preventDefault();
      mover.current(e.key === "ArrowDown" ? 1 : -1);
    }
    window.addEventListener("keydown", tecla);
    return () => window.removeEventListener("keydown", tecla);
  }, []);

  const fora = useMutation({
    mutationFn: (d: DocumentoVista) => foraDeEscopo(d.id, d.versao),
    onSuccess: (_r, d) => avancar(d.id),
    onError: (e) => setErro(mensagemDeErro(e)),
  });

  if (fila.isPending) return <div aria-busy="true" aria-label="Carregando a fila" className="h-96 animate-pulse rounded-3xl bg-texto/6" />;
  if (fila.error) return <Aviso tom="perigo">{mensagemDeErro(fila.error)}</Aviso>;

  const m = total;
  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-end justify-between gap-2">
        <div className="flex flex-col gap-1">
          <h1 className="text-3xl font-bold tracking-tight">A classificar</h1>
          <p className="text-texto-suave" aria-live="polite">
            {feitosN} de {m} classificados
          </p>
        </div>
      </div>
      {erro && <Aviso tom="perigo">{erro}</Aviso>}
      <SugestoesDaPasta pasta={pastaSugerida} aoFechar={() => setPastaSugerida(null)} aoAplicar={emMassa} />
      {!doc ? (
        <div className="anima-item flex flex-col items-center gap-2 rounded-3xl bg-superficie px-5 py-10 text-center shadow-suave">
          <CircleCheck aria-hidden className="size-8 text-sucesso" />
          <p className="text-lg font-semibold">Nada a classificar.</p>
        </div>
      ) : (
        <div className="grid gap-4 lg:grid-cols-12">
          <aside className="flex h-120 flex-col gap-2 rounded-3xl bg-superficie p-2 shadow-suave lg:col-span-3 lg:h-auto lg:max-h-dvh">
            <Fila
              linhas={linhas}
              atualId={doc.id}
              selecionados={selecionados}
              aoAbrir={(id) => {
                setAtualId(id);
                setFoco((n) => n + 1);
              }}
              aoSugerir={setPastaSugerida}
              aoMarcarPasta={(grupo, marcado) =>
                setSelecionados((s) => {
                  const n = new Set(s);
                  for (const d of docs.filter((x) => x.grupo_origem === grupo)) {
                    if (marcado) n.add(d.id);
                    else n.delete(d.id);
                  }
                  return n;
                })
              }
              aoMarcar={(id, marcado) =>
                setSelecionados((s) => {
                  const n = new Set(s);
                  if (marcado) n.add(id);
                  else n.delete(id);
                  return n;
                })
              }
            />
          </aside>
          <section aria-label="Prévia" className="lg:col-span-5">
            <Previa key={doc.id} documentoId={doc.id} versao={atual(doc).n} mime={atual(doc).mime} nome={nomeDoc(doc)} className="h-120 lg:h-176" />
          </section>
          <section aria-label="Classificação" className="flex flex-col gap-4 lg:col-span-4">
            {selecionados.size > 0 && (
              <AplicarSelecionados ids={[...selecionados]} equipe={equipe} aoFeito={emMassa} />
            )}
            <div className="flex flex-col gap-1">
              <p className="truncate text-lg font-semibold">{nomeDoc(doc)}</p>
              <p className="text-sm text-texto-fraco">
                {doc.grupo_origem}
                {doc.paginas.length > 1 ? ` · ${doc.paginas.length} páginas` : ""}
              </p>
            </div>
            <Formulario key={doc.id} doc={doc} equipe={equipe} aoClassificado={() => avancar(doc.id)} aoPular={pular} aoForaDeEscopo={() => fora.mutate(doc)} foco={foco} />
          </section>
        </div>
      )}
    </div>
  );
}
