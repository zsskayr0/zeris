// Acervo de documentos (F1, fatia 3; ZERIS-FRONTEND §6.3): lista com chips de filtro e "Agrupar por Pessoa › Categoria";
// ao lado, a prévia e os metadados editáveis. "Substituir arquivo" cria nova versão; a lixeira restaura. Documento de
// classe sensível mostra cadeado, a classe e "Acesso registrado" (o servidor grava cada abertura: ADR 0013).
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { FileText, FileUp, Inbox, Lock, RotateCcw, ShieldAlert, ShieldCheck, Trash2 } from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import {
  alterarDocumento,
  consultaAcervo,
  consultaTotalAClassificar,
  type DocumentoVista,
  enviarComProgresso,
  type FiltrosAcervo,
  paraLixeira,
  restaurar,
  ROTULO_ORIGEM,
  substituirArquivo,
} from "@/api/documentos";
import { type ClasseSensibilidade, consultaCategorias } from "@/api/ficha";
import { Previa } from "@/componentes/documentos/Previa";
import { AreaArquivo } from "@/componentes/ui/arquivo";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Interruptor } from "@/componentes/ui/interruptor";
import { Seletor } from "@/componentes/ui/seletor";
import { type DataIso, formatarDataCurta } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { TIPOS_CAPTURA } from "@/telas/Capturar";

export const ROTULO_CLASSE = {
  geral: "Geral",
  pessoal: "Pessoal",
  saude: "Saúde",
  beneficios: "Benefícios",
  remuneracao: "Remuneração",
  bancario: "Bancário",
  disciplinar: "Disciplinar",
  sensivel: "Sensível",
} as const satisfies Record<ClasseSensibilidade, string>;

const versaoAtual = (d: DocumentoVista) => {
  const originais = d.versoes.filter((v) => !v.derivado);
  return originais.reduce((a, b) => (b.n > a.n ? b : a), originais[0] ?? d.versoes[0]!);
};

/** Um chip de filtro: um seletor compacto que mostra o valor escolhido. */
function Chip<V extends string>({ rotulo, opcoes, valor, aoMudar }: { rotulo: string; opcoes: { valor: V; rotulo: string }[]; valor: V; aoMudar: (v: V) => void }) {
  return <Seletor rotulo={rotulo} opcoes={[{ valor: "" as V, rotulo: `${rotulo}: todos` }, ...opcoes]} valor={valor} aoMudar={aoMudar} className="w-auto" />;
}

function SeloBackup({ d }: { d: DocumentoVista }) {
  const Icone = d.selo_backup.protegido ? ShieldCheck : ShieldAlert;
  return (
    <span className={cn("flex items-center gap-1.5 text-sm", d.selo_backup.protegido ? "text-sucesso" : "text-texto-suave")}>
      <Icone aria-hidden className="size-4" />
      {d.selo_backup.texto}
    </span>
  );
}

function Detalhe({ d }: { d: DocumentoVista }) {
  const qc = useQueryClient();
  const { data: categorias = [] } = useQuery(consultaCategorias);
  const [titulo, setTitulo] = useState(d.titulo);
  const [categoria, setCategoria] = useState(d.categoria_id);
  const [data, setData] = useState<DataIso | null>(d.data_referencia ?? null);
  const [validade, setValidade] = useState<DataIso | null>(d.valido_ate ?? null);
  const [progresso, setProgresso] = useState<number | null>(null);
  const v = versaoAtual(d);
  const mudou = titulo.trim() !== d.titulo || categoria !== d.categoria_id || data !== (d.data_referencia ?? null) || validade !== (d.valido_ate ?? null);
  const atualizar = () => void qc.invalidateQueries({ queryKey: ["documentos"] });
  const salvar = useMutation({
    mutationFn: () => alterarDocumento(d.id, { versao: d.versao, titulo: titulo.trim(), categoria_id: categoria, data_referencia: data, valido_ate: validade }),
    onSuccess: atualizar,
  });
  const lixeira = useMutation({ mutationFn: () => (d.estado === "lixeira" ? restaurar(d.id, d.versao) : paraLixeira(d.id, d.versao)), onSuccess: atualizar });
  const substituir = useMutation({
    mutationFn: async (f: File) => {
      const r = await enviarComProgresso(f, setProgresso);
      return substituirArquivo(d.id, d.versao, r.sha256, f.name);
    },
    onSettled: () => setProgresso(null),
    onSuccess: atualizar,
  });
  const sensivel = d.classe_sensibilidade !== "geral";
  const opcoesCat = useMemo(() => categorias.filter((c) => c.ativa || c.id === d.categoria_id).map((c) => ({ valor: c.id, rotulo: c.nome })), [categorias, d.categoria_id]);

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-1">
        <h2 className="truncate text-xl font-semibold">{d.titulo}</h2>
        <p className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-texto-suave">
          {d.pessoa_id ? (
            <Link to="/pessoas/$id" params={{ id: d.pessoa_id }} search={{ aba: "documentos" }} className="font-medium text-primaria hover:underline">
              {d.pessoa_nome}
            </Link>
          ) : (
            <span>Sem pessoa</span>
          )}
          <span>{ROTULO_ORIGEM[d.origem]}</span>
          <span>versão {v.n}</span>
        </p>
        {sensivel && (
          <p className="flex items-center gap-1.5 text-sm text-aviso">
            <Lock aria-hidden className="size-4" />
            {ROTULO_CLASSE[d.classe_sensibilidade]} · Acesso registrado
          </p>
        )}
        <SeloBackup d={d} />
      </div>
      <Previa key={`${d.id}-${v.n}`} documentoId={d.id} versao={v.n} mime={v.mime} nome={d.titulo} className="h-120" />
      {d.estado === "ativo" && (
        <div className="grid gap-3 sm:grid-cols-2">
          <Campo rotulo="Título" value={titulo} onChange={(e) => setTitulo(e.target.value)} />
          <div className="flex flex-col gap-1.5">
            <span className="text-sm font-medium text-texto-suave">Categoria</span>
            <Seletor rotulo="Categoria" opcoes={opcoesCat} valor={categoria} aoMudar={setCategoria} />
          </div>
          <CampoData rotulo="Data do documento" valor={data} aoMudar={setData} />
          <CampoData rotulo="Válido até" valor={validade} aoMudar={setValidade} />
        </div>
      )}
      {(salvar.error || lixeira.error || substituir.error) && <Aviso tom="perigo">{mensagemDeErro(salvar.error ?? lixeira.error ?? substituir.error)}</Aviso>}
      {progresso != null && <p aria-live="polite">Enviando {Math.round(progresso * 100)}%…</p>}
      <div className="flex flex-wrap items-start gap-2">
        {d.estado === "ativo" && (
          <>
            <Botao disabled={!mudou || !titulo.trim()} carregando={salvar.isPending} onClick={() => salvar.mutate()}>
              Salvar
            </Botao>
            <AreaArquivo
              accept={TIPOS_CAPTURA}
              compacto
              rotuloBotao="Substituir arquivo"
              icone={FileUp}
              recusa="Esse tipo de arquivo não é aceito."
              desativado={substituir.isPending}
              aoEscolher={(f) => substituir.mutate(f)}
            />
          </>
        )}
        <Botao variante={d.estado === "lixeira" ? "secundaria" : "fantasma"} carregando={lixeira.isPending} onClick={() => lixeira.mutate()}>
          {d.estado === "lixeira" ? <RotateCcw aria-hidden className="size-4" /> : <Trash2 aria-hidden className="size-4" />}
          {d.estado === "lixeira" ? "Restaurar" : "Para a lixeira"}
        </Botao>
      </div>
    </div>
  );
}

export function TelaAcervo() {
  const [f, setF] = useState<FiltrosAcervo>({ estado: "ativo" });
  const [busca, setBusca] = useState("");
  const [agrupar, setAgrupar] = useState(true);
  const [atualId, setAtualId] = useState<string | null>(null);
  const { data: categorias = [] } = useQuery(consultaCategorias);
  const { data: pendentes = 0 } = useQuery(consultaTotalAClassificar);

  // A busca vai ao servidor depois de uma pausa na digitação.
  useEffect(() => {
    const t = setTimeout(() => setF((x) => ({ ...x, busca: busca.trim() || undefined })), 250);
    return () => clearTimeout(t);
  }, [busca]);

  const acervo = useQuery(consultaAcervo(f));
  const itens = acervo.data?.itens ?? [];
  const atual = itens.find((d) => d.id === atualId) ?? itens[0];
  const muda = <K extends keyof FiltrosAcervo>(k: K) => (v: string) => setF((x) => ({ ...x, [k]: v || undefined }));

  const grupos = useMemo(() => {
    if (!agrupar) return [{ chave: "", titulo: null as string | null, itens }];
    const m = new Map<string, DocumentoVista[]>();
    for (const d of itens) {
      const k = `${d.pessoa_nome ?? "Sem pessoa"} › ${d.categoria_nome}`;
      m.set(k, [...(m.get(k) ?? []), d]);
    }
    return [...m].map(([k, ds]) => ({ chave: k, titulo: k, itens: ds }));
  }, [itens, agrupar]);

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h1 className="text-3xl font-bold tracking-tight">Documentos</h1>
          <p className="text-texto-suave">{acervo.data ? `${acervo.data.total} ${acervo.data.total === 1 ? "documento" : "documentos"}` : " "}</p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
        <Link to="/documentos/importacoes" className="inline-flex h-10 items-center rounded-xl px-3 font-semibold text-texto-suave transition-colors hover:bg-texto/8">
          Importações
        </Link>
        <Link to="/documentos/cruzamento" className="inline-flex h-10 items-center rounded-xl px-3 font-semibold text-texto-suave transition-colors hover:bg-texto/8">
          Cruzamento
        </Link>
        <Link
          to="/documentos/a-classificar"
          className="inline-flex h-10 items-center gap-2 rounded-xl bg-texto/8 px-4 font-semibold transition-colors hover:bg-texto/12"
        >
          <Inbox aria-hidden className="size-4" />
          A classificar
          {pendentes > 0 && <span className="rounded-full bg-primaria px-2 text-sm text-sobre-primaria">{pendentes}</span>}
        </Link>
        </div>
      </div>

      <div role="group" aria-label="Filtros" className="flex flex-wrap items-center gap-2">
        <div className="w-full sm:w-64">
          <Campo rotulo="Buscar" placeholder="Título ou nome do arquivo" value={busca} onChange={(e) => setBusca(e.target.value)} />
        </div>
        <Chip rotulo="Categoria" opcoes={categorias.map((c) => ({ valor: c.id, rotulo: c.nome }))} valor={f.categoria_id ?? ""} aoMudar={muda("categoria_id")} />
        <Chip
          rotulo="Pessoa"
          opcoes={[
            { valor: "ativo", rotulo: "Pessoa ativa" },
            { valor: "desligado", rotulo: "Pessoa desligada" },
          ]}
          valor={f.situacao ?? ""}
          aoMudar={muda("situacao")}
        />
        <Chip
          rotulo="Validade"
          opcoes={[
            { valor: "vencido", rotulo: "Vencido" },
            { valor: "a_vencer", rotulo: "A vencer" },
            { valor: "valido", rotulo: "Válido" },
            { valor: "sem_validade", rotulo: "Sem validade" },
          ]}
          valor={f.validade ?? ""}
          aoMudar={muda("validade")}
        />
        <Chip rotulo="Origem" opcoes={Object.entries(ROTULO_ORIGEM).map(([valor, rotulo]) => ({ valor, rotulo }))} valor={f.origem ?? ""} aoMudar={muda("origem")} />
        <Chip
          rotulo="Estado"
          opcoes={[
            { valor: "ativo", rotulo: "Ativos" },
            { valor: "lixeira", rotulo: "Lixeira" },
            { valor: "fora_de_escopo", rotulo: "Fora de escopo" },
          ]}
          valor={f.estado ?? ""}
          aoMudar={muda("estado")}
        />
        <span className="flex items-center gap-2">
          <Interruptor rotulo="Agrupar por Pessoa › Categoria" ligado={agrupar} aoMudar={setAgrupar} />
          <span aria-hidden className="text-sm text-texto-suave">
            Agrupar por Pessoa › Categoria
          </span>
        </span>
      </div>

      {acervo.error ? (
        <Aviso tom="perigo">{mensagemDeErro(acervo.error)}</Aviso>
      ) : acervo.isPending ? (
        <div aria-busy="true" aria-label="Carregando documentos" className="h-96 animate-pulse rounded-3xl bg-texto/6" />
      ) : itens.length === 0 ? (
        <p className="rounded-3xl bg-superficie px-5 py-8 text-center text-texto-suave shadow-suave">Nenhum documento com estes filtros.</p>
      ) : (
        <div className="grid gap-4 lg:grid-cols-12">
          <nav aria-label="Documentos" className="flex flex-col gap-3 rounded-3xl bg-superficie p-2 shadow-suave lg:col-span-5">
            {grupos.map((g) => (
              <div key={g.chave} className="flex flex-col">
                {g.titulo && <p className="px-2 pt-2 pb-1 text-xs font-semibold tracking-wide text-texto-fraco uppercase">{g.titulo}</p>}
                <ul className="flex flex-col">
                  {g.itens.map((d) => (
                    <li key={d.id}>
                      <button
                        type="button"
                        onClick={() => setAtualId(d.id)}
                        aria-current={d.id === atual?.id ? "true" : undefined}
                        className={cn("flex w-full items-center gap-3 rounded-xl px-2 py-2 text-left transition-colors", d.id === atual?.id ? "bg-primaria-fundo" : "hover:bg-texto/6")}
                      >
                        <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-texto/6 text-texto-suave">
                          {d.classe_sensibilidade !== "geral" ? <Lock aria-label="Sensível" className="size-4" /> : <FileText aria-hidden className="size-4" />}
                        </span>
                        <span className="flex min-w-0 flex-col">
                          <span className="truncate font-medium">{d.titulo}</span>
                          <span className="truncate text-xs text-texto-fraco">
                            {agrupar ? "" : `${d.pessoa_nome ?? "Sem pessoa"} · ${d.categoria_nome} · `}
                            {d.data_referencia ? formatarDataCurta(d.data_referencia) : "sem data"}
                            {d.vencido ? " · vencido" : ""}
                          </span>
                        </span>
                      </button>
                    </li>
                  ))}
                </ul>
              </div>
            ))}
          </nav>
          <section aria-label="Documento" className="rounded-3xl bg-superficie p-5 shadow-suave lg:col-span-7">
            {atual && <Detalhe key={`${atual.id}-${atual.versao}`} d={atual} />}
          </section>
        </div>
      )}
    </div>
  );
}
