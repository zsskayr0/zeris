import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { ArrowDown, ArrowUp, CalendarClock, Check, ChevronRight, Columns3, Download, Eye, History, LayoutGrid, List, ListFilter, Phone, Search, UserRoundPlus, X } from "lucide-react";
import { type CSSProperties, type KeyboardEvent, type ReactNode, useMemo, useRef, useState } from "react";
import { consultaEu } from "@/api/consultas";
import {
  consultaEquipes,
  consultaPessoas,
  type FiltrosPessoas,
  type PessoaLinha,
  revelar as revelarCampo,
  ROTULO_SITUACAO,
  ROTULO_VINCULO,
  ROTULO_VISAO,
  type Situacao,
  type TipoVinculo,
  type Visao,
} from "@/api/pessoas";
import { Avatar } from "@/componentes/Avatar";
import { ChipAgendada, EtiquetaVinculo, Matricula, rotuloSituacao, SeloSituacao } from "@/componentes/pessoas/etiquetas";
import { Aviso } from "@/componentes/ui/aviso";
import { Balao } from "@/componentes/ui/balao";
import { Botao } from "@/componentes/ui/botao";
import { Calendario } from "@/componentes/ui/data";
import { Interruptor } from "@/componentes/ui/interruptor";
import { Segmentos } from "@/componentes/ui/segmentos";
import { normalizarBusca } from "@/componentes/ui/seletor";
import { mascararCpf } from "@/lib/cpf";
import { formatarData, formatarDataCurta, formatarDataExtenso, hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { NovaPessoa } from "@/telas/NovaPessoa";
import { Exportar } from "@/telas/pessoas/Exportar";
import { AlterarEmLote, BarraSelecao, CaixaSelecao, useSelecao } from "@/telas/pessoas/Lote";
import { Quadro } from "@/telas/pessoas/Quadro";

export type BuscaPessoas = {
  visao?: Visao | undefined;
  em?: string | undefined;
  busca?: string | undefined;
  vinculo?: TipoVinculo[] | undefined;
  equipe?: string[] | undefined;
  situacao?: Situacao[] | undefined;
  colunas?: string[] | undefined;
  ordem?: string | undefined;
  novo?: boolean | undefined;
  aba?: "quadro" | undefined;
  quadro?: "organograma" | undefined;
};

type Coluna = {
  id: string;
  titulo: string;
  padrao: boolean;
  ordenar?: (l: PessoaLinha) => string;
  celula: (l: PessoaLinha, extra: { cpf: (l: PessoaLinha) => ReactNode }) => ReactNode;
  className?: string;
};

const COLUNAS: Coluna[] = [
  {
    id: "matricula",
    titulo: "Matrícula",
    padrao: true,
    ordenar: (l) => String(l.matricula ?? ""),
    celula: (l) => <Matricula n={l.matricula} className="text-texto-suave" />,
  },
  {
    id: "vinculo",
    titulo: "Vínculo",
    padrao: true,
    ordenar: (l) => (l.vinculo ? ROTULO_VINCULO[l.vinculo.tipo] : ""),
    celula: (l) => (l.vinculo ? <EtiquetaVinculo tipo={l.vinculo.tipo} /> : "—"),
  },
  {
    id: "cargo",
    titulo: "Cargo",
    padrao: true,
    ordenar: (l) => l.cargo?.nome ?? "",
    celula: (l) => (
      <span className="flex min-w-0 flex-col items-start gap-1">
        <span className="truncate">{l.cargo?.nome ?? "—"}</span>
        {l.agendadas.map((a) => (
          <ChipAgendada key={`${a.campo}-${a.a_partir_de}`} a={a} />
        ))}
      </span>
    ),
    className: "min-w-44",
  },
  {
    id: "situacao",
    titulo: "Situação",
    padrao: true,
    ordenar: (l) => rotuloSituacao(l.situacao),
    celula: (l) => <SeloSituacao situacao={l.situacao} />,
  },
  {
    id: "equipe",
    titulo: "Equipe",
    padrao: true,
    ordenar: (l) => l.equipe?.codigo ?? "",
    celula: (l) =>
      l.equipe ? (
        <span className="font-mono text-sm">
          {l.equipe.codigo}
          <span className="sr-only">{l.equipe.turno === "N" ? ", noturno" : ", diurno"}</span>
        </span>
      ) : (
        <span className="text-texto-fraco">—</span>
      ),
  },
  {
    id: "admissao",
    titulo: "Admissão",
    padrao: true,
    ordenar: (l) => l.vinculo?.inicio ?? "",
    celula: (l) => <span className="tabular-nums">{formatarDataCurta(l.vinculo?.inicio)}</span>,
  },
  {
    id: "telefone",
    titulo: "Telefone",
    padrao: true,
    celula: (l) => <span className="whitespace-nowrap tabular-nums">{l.telefone ?? "—"}</span>,
  },
  {
    id: "nascimento",
    titulo: "Nascimento",
    padrao: false,
    ordenar: (l) => l.nascimento?.slice(5) ?? "",
    celula: (l) => <span className="tabular-nums">{formatarDataCurta(l.nascimento)}</span>,
  },
  { id: "cpf", titulo: "CPF", padrao: false, celula: (l, { cpf }) => cpf(l) },
];

const VISOES: Visao[] = ["equipe_atual", "externos", "desligados", "todos"];

/** Pessoas (ZERIS-FRONTEND §3.1): visões de fábrica, "situação em", filtros em chips, busca e colunas sob demanda. */
export function TelaPessoas() {
  const busca = useSearch({ strict: false }) as BuscaPessoas;
  const navigate = useNavigate();
  const visao = busca.visao ?? "equipe_atual";
  const hj = hoje();
  const em = busca.em && busca.em !== hj ? busca.em : undefined;
  const [termo, setTermo] = useState(busca.busca ?? "");
  // A tabela só traz a matrícula atual; uma matrícula antiga (com ou sem "#") é procurada no servidor, que conhece todas.
  const termoMatricula = /^#?\s*\d{1,7}$/.test(termo.trim()) ? termo.trim() : undefined;
  const filtros: FiltrosPessoas = { visao, em, busca: termoMatricula, vinculo: busca.vinculo, equipe: busca.equipe, situacao: busca.situacao };
  const pessoas = useQuery(consultaPessoas(filtros));
  const colunas = COLUNAS.filter((c) => (busca.colunas ? busca.colunas.includes(c.id) : c.padrao));
  const { data: eu } = useQuery(consultaEu);
  const podeEditar = eu?.capacidades.editar_dados === true;
  const [cpfs, setCpfs] = useState<Record<string, string>>({});
  const [erroCpf, setErroCpf] = useState<string | null>(null);

  function mudar(parcial: Partial<BuscaPessoas>, substituir = true) {
    void navigate({ to: "/pessoas", search: (s: BuscaPessoas) => ({ ...s, ...parcial }), replace: substituir } as never);
  }

  const [campoOrdem, direcao] = (busca.ordem ?? "nome:asc").split(":") as [string, "asc" | "desc"];
  const linhas = useMemo(() => {
    const t = normalizarBusca(termo.trim());
    const doServidor = !!termoMatricula && !pessoas.isPlaceholderData;
    const filtradas = (pessoas.data ?? []).filter(
      (l) => !t || doServidor || normalizarBusca(`#${l.matricula ?? ""} ${l.nome} ${l.apelido ?? ""} ${l.cargo?.nome ?? ""} ${l.equipe?.codigo ?? ""}`).includes(t),
    );
    const col = COLUNAS.find((c) => c.id === campoOrdem);
    const chave = col?.ordenar ?? ((l: PessoaLinha) => l.nome);
    return [...filtradas].sort((a, b) => chave(a).localeCompare(chave(b), "pt-BR", { numeric: true }) * (direcao === "desc" ? -1 : 1));
  }, [pessoas.data, pessoas.isPlaceholderData, termo, termoMatricula, campoOrdem, direcao]);

  const idsVisiveis = useMemo(() => linhas.map((l) => l.id), [linhas]);
  const selecao = useSelecao(idsVisiveis);
  const [loteAberto, setLoteAberto] = useState(false);
  const [exportando, setExportando] = useState(false);
  const pessoasLote = useMemo(() => linhas.filter((l) => selecao.selecionadas.includes(l.id)).map((l) => ({ id: l.id, nome: l.nome, vinculoId: l.vinculo?.id ?? null })), [linhas, selecao.selecionadas]);

  async function revelar(l: PessoaLinha) {
    setErroCpf(null);
    try {
      const { cpf } = await revelarCampo(l.id, "cpf");
      setCpfs((c) => ({ ...c, [l.id]: cpf ? mascararCpf(cpf) : "—" }));
    } catch (e) {
      setErroCpf(mensagemDeErro(e));
    }
  }

  const celulaCpf = (l: PessoaLinha) =>
    cpfs[l.id] ? (
      <span className="font-mono text-sm tabular-nums">{cpfs[l.id]}</span>
    ) : l.cpf_mascarado ? (
      <span className="flex items-center gap-1.5">
        <span className="font-mono text-sm text-texto-suave tabular-nums">{l.cpf_mascarado}</span>
        <button
          type="button"
          onClick={(e) => {
            e.stopPropagation();
            void revelar(l);
          }}
          aria-label={`Revelar CPF de ${l.nome}`}
          className="grid size-7 place-items-center rounded-lg text-texto-fraco transition-colors hover:bg-texto/8 hover:text-texto"
        >
          <Eye aria-hidden className="size-4" />
        </button>
      </span>
    ) : (
      <span className="text-texto-fraco">—</span>
    );

  const temFiltro = !!(busca.vinculo?.length || busca.equipe?.length || busca.situacao?.length);

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h1 className="text-3xl font-bold tracking-tight">Pessoas</h1>
          <p aria-live="polite" className="text-texto-suave tabular-nums">
            {pessoas.isPending ? "Carregando…" : `${linhas.length} ${linhas.length === 1 ? "pessoa" : "pessoas"}`}
          </p>
        </div>
        <Botao onClick={() => mudar({ novo: true }, false)}>
          <UserRoundPlus aria-hidden className="size-4.5" />
          Novo
        </Botao>
      </div>

      <Segmentos
        rotulo="Lista ou quadro"
        opcoes={[
          { valor: "lista", rotulo: "Lista", icone: <List aria-hidden className="size-4" /> },
          { valor: "quadro", rotulo: "Quadro", icone: <LayoutGrid aria-hidden className="size-4" /> },
        ]}
        valor={busca.aba ?? "lista"}
        aoMudar={(a) => mudar({ aba: a === "quadro" ? "quadro" : undefined })}
        className="w-full sm:w-72"
      />

      {busca.aba === "quadro" ? (
        <>
          <div className="flex flex-wrap items-center gap-2">
            <SituacaoEm em={em} aoMudar={(d) => mudar({ em: d === hj ? undefined : d })} rotulo="Quadro em" />
          </div>
          <Quadro
            em={em ?? hj}
            visao={busca.quadro ?? "colunas"}
            aoMudarVisao={(v) => mudar({ quadro: v === "organograma" ? v : undefined })}
            aoNovo={() => mudar({ novo: true }, false)}
          />
        </>
      ) : (
        <>
      <div className="flex flex-wrap items-center gap-2">
        <Segmentos
          rotulo="Visão"
          opcoes={VISOES.map((v) => ({ valor: v, rotulo: ROTULO_VISAO[v] }))}
          valor={visao}
          aoMudar={(v) => mudar({ visao: v === "equipe_atual" ? undefined : v })}
          className="max-md:w-full"
        />
        <SituacaoEm em={em} aoMudar={(d) => mudar({ em: d === hj ? undefined : d })} />
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <div className="flex h-10 min-w-56 flex-1 items-center gap-2 rounded-xl bg-texto/6 px-3 transition-colors focus-within:bg-texto/10 md:max-w-80">
          <Search aria-hidden className="size-4 shrink-0 text-texto-fraco" />
          <input
            type="text"
            inputMode="search"
            aria-label="Buscar pessoa"
            placeholder="Buscar"
            value={termo}
            onChange={(e) => {
              setTermo(e.target.value);
              mudar({ busca: e.target.value || undefined });
            }}
            className="h-full min-w-0 flex-1 bg-transparent outline-none placeholder:text-texto-fraco"
          />
          {termo && (
            <button
              type="button"
              aria-label="Limpar busca"
              onClick={() => {
                setTermo("");
                mudar({ busca: undefined });
              }}
              className="grid size-6 place-items-center rounded-full text-texto-fraco hover:bg-texto/10 hover:text-texto"
            >
              <X aria-hidden className="size-3.5" />
            </button>
          )}
        </div>
        <Chips busca={busca} aoMudar={mudar} />
        {temFiltro && (
          <button
            type="button"
            onClick={() => mudar({ vinculo: undefined, equipe: undefined, situacao: undefined })}
            className="h-8 rounded-full px-3 text-sm font-medium text-texto-suave transition-colors hover:bg-texto/6 hover:text-texto"
          >
            Limpar
          </button>
        )}
        <EscolherColunas visiveis={colunas.map((c) => c.id)} aoMudar={(ids) => mudar({ colunas: ids })} />
        <button
          type="button"
          aria-haspopup="dialog"
          onClick={() => setExportando(true)}
          className="flex h-8 items-center gap-1.5 rounded-full px-3 text-sm font-medium text-texto-suave transition-colors hover:bg-texto/6 hover:text-texto max-md:ml-auto"
        >
          <Download aria-hidden className="size-4" />
          Exportar
        </button>
      </div>

      {em && (
        <div className="anima-subir flex items-center gap-3 rounded-2xl bg-info-fundo px-4 py-3 text-info">
          <History aria-hidden className="size-5 shrink-0" />
          <p className="flex-1 text-texto">
            Como estava em <strong className="font-semibold">{formatarDataExtenso(em)}</strong>.
          </p>
          <button
            type="button"
            onClick={() => mudar({ em: undefined })}
            className="h-8 rounded-full px-3 text-sm font-semibold text-info transition-colors hover:bg-info/10"
          >
            Voltar para hoje
          </button>
        </div>
      )}

      {erroCpf && <Aviso tom="perigo">{erroCpf}</Aviso>}
      {pessoas.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(pessoas.error)}</Aviso>
      ) : (
        <>
          <Tabela
            linhas={linhas}
            colunas={colunas}
            carregando={pessoas.isPending}
            ordem={{ campo: campoOrdem, direcao }}
            aoOrdenar={(c) => mudar({ ordem: c === campoOrdem && direcao === "asc" ? `${c}:desc` : c === "nome" ? undefined : `${c}:asc` })}
            cpf={celulaCpf}
            em={em}
            selecao={podeEditar && !pessoas.isPending ? selecao : null}
          />
          <Cartoes linhas={linhas} carregando={pessoas.isPending} em={em} />
          {!pessoas.isPending && linhas.length === 0 && (
            <p className="anima-item rounded-3xl bg-superficie px-5 py-8 text-center text-texto-suave">
              {termo || temFiltro ? "Ninguém com esses filtros." : "Ninguém nesta visão."}
            </p>
          )}
        </>
      )}
        </>
      )}
      {podeEditar && busca.aba !== "quadro" && (
        <>
          <BarraSelecao
            quantas={selecao.selecionadas.length}
            total={linhas.length}
            aoSelecionarTodas={() => selecao.todas(true)}
            aoLimpar={selecao.limpar}
            aoAlterarCampo={() => setLoteAberto(true)}
            aoMesclar={
              eu?.capacidades.administrar_plataforma
                ? () => {
                    const [a, b] = selecao.selecionadas;
                    void navigate({ to: "/pessoas/mesclar", search: { a, b } } as never);
                  }
                : undefined
            }
          />
          <AlterarEmLote aberto={loteAberto} pessoas={pessoasLote} aoFechar={() => setLoteAberto(false)} aoConcluir={selecao.limpar} />
        </>
      )}
      <Exportar
        aberto={exportando}
        aoFechar={() => setExportando(false)}
        colunas={colunas.map((c) => ({ id: c.id, titulo: c.titulo }))}
        filtros={{ ...filtros, busca: termo.trim() || undefined }}
        quantas={linhas.length}
      />
      <NovaPessoa aberto={!!busca.novo} aoFechar={() => mudar({ novo: undefined })} rapido={busca.aba === "quadro"} />
    </div>
  );
}

/** "Situação em [data]": reconstrói a tabela numa data passada. */
function SituacaoEm({ em, aoMudar, rotulo = "Situação em" }: { em: string | undefined; aoMudar: (d: string) => void; rotulo?: string }) {
  const [aberto, setAberto] = useState(false);
  const ancora = useRef<HTMLButtonElement>(null);
  return (
    <>
      <button
        ref={ancora}
        type="button"
        aria-haspopup="dialog"
        aria-expanded={aberto}
        onClick={() => setAberto((a) => !a)}
        className={cn(
          "flex h-10 items-center gap-2 rounded-xl px-3 font-medium transition-colors",
          em ? "bg-info-fundo text-info" : "bg-texto/6 text-texto-suave hover:bg-texto/10 hover:text-texto",
        )}
      >
        <CalendarClock aria-hidden className="size-4.5" strokeWidth={1.75} />
        <span>
          {rotulo}: <span className="tabular-nums">{em ? formatarData(em) : "hoje"}</span>
        </span>
      </button>
      <Balao ancora={ancora} aberto={aberto} aoFechar={() => setAberto(false)} rotulo={rotulo}>
        <div className="flex flex-col gap-3">
          <Calendario
            valor={em ?? hoje()}
            aoEscolher={(d) => {
              aoMudar(d);
              setAberto(false);
            }}
          />
          <Botao
            variante="secundaria"
            tamanho="pequeno"
            onClick={() => {
              aoMudar(hoje());
              setAberto(false);
            }}
          >
            Hoje
          </Botao>
        </div>
      </Balao>
    </>
  );
}

type CampoFiltro = "vinculo" | "situacao" | "equipe";

/** Filtros ativos em chips ("Vínculo é CLT, Informal ×") e "+ Filtro". */
function Chips({ busca, aoMudar }: { busca: BuscaPessoas; aoMudar: (p: Partial<BuscaPessoas>) => void }) {
  const { data: equipes } = useQuery(consultaEquipes);
  const opcoes: Record<CampoFiltro, { titulo: string; itens: Array<{ valor: string; rotulo: string }> }> = {
    vinculo: { titulo: "Vínculo", itens: (Object.keys(ROTULO_VINCULO) as TipoVinculo[]).map((v) => ({ valor: v, rotulo: ROTULO_VINCULO[v] })) },
    situacao: { titulo: "Situação", itens: (Object.keys(ROTULO_SITUACAO) as Situacao[]).map((v) => ({ valor: v, rotulo: ROTULO_SITUACAO[v] })) },
    equipe: { titulo: "Equipe", itens: (equipes ?? []).map((e) => ({ valor: e.id, rotulo: e.codigo })) },
  };
  const ativos = (["vinculo", "situacao", "equipe"] as const).filter((c) => busca[c]?.length);
  return (
    <>
      {ativos.map((c) => (
        <ChipFiltro
          key={c}
          titulo={opcoes[c].titulo}
          itens={opcoes[c].itens}
          escolhidos={busca[c] ?? []}
          aoMudar={(v) => aoMudar({ [c]: v.length ? v : undefined })}
        />
      ))}
      <NovoFiltro campos={opcoes} ativos={ativos} aoEscolher={(c, v) => aoMudar({ [c]: v })} />
    </>
  );
}

function ListaEscolha({
  itens,
  escolhidos,
  aoMudar,
  rotulo,
}: {
  itens: Array<{ valor: string; rotulo: string }>;
  escolhidos: string[];
  aoMudar: (v: string[]) => void;
  rotulo: string;
}) {
  return (
    <div role="group" aria-label={rotulo} className="flex min-w-48 flex-col gap-0.5">
      {itens.map((i) => {
        const marcado = escolhidos.includes(i.valor);
        return (
          <button
            key={i.valor}
            type="button"
            role="checkbox"
            aria-checked={marcado}
            onClick={() => aoMudar(marcado ? escolhidos.filter((x) => x !== i.valor) : [...escolhidos, i.valor])}
            className="flex h-9 items-center gap-2.5 rounded-lg px-2 text-left transition-colors hover:bg-texto/6"
          >
            <span
              aria-hidden
              className={cn(
                "grid size-4.5 place-items-center rounded-md transition-all duration-150 ease-mola",
                marcado ? "scale-100 bg-primaria text-sobre-primaria" : "bg-texto/10",
              )}
            >
              {marcado && <Check className="size-3.5" strokeWidth={3} />}
            </span>
            {i.rotulo}
          </button>
        );
      })}
    </div>
  );
}

function ChipFiltro({
  titulo,
  itens,
  escolhidos,
  aoMudar,
}: {
  titulo: string;
  itens: Array<{ valor: string; rotulo: string }>;
  escolhidos: string[];
  aoMudar: (v: string[]) => void;
}) {
  const [aberto, setAberto] = useState(false);
  const ancora = useRef<HTMLDivElement>(null);
  const rotulos = escolhidos.map((v) => itens.find((i) => i.valor === v)?.rotulo ?? v).join(", ");
  return (
    <div ref={ancora} className="anima-item flex h-8 items-center rounded-full bg-primaria-fundo text-sm text-primaria">
      <button
        type="button"
        aria-haspopup="dialog"
        aria-expanded={aberto}
        onClick={() => setAberto((a) => !a)}
        className="flex h-full items-center gap-1 rounded-l-full pr-1 pl-3"
      >
        <span className="font-normal text-texto-suave">{titulo} é</span>
        <span className="max-w-48 truncate font-semibold">{rotulos}</span>
      </button>
      <button
        type="button"
        aria-label={`Tirar o filtro ${titulo}`}
        onClick={() => aoMudar([])}
        className="mr-1 grid size-6 place-items-center rounded-full transition-colors hover:bg-primaria/15"
      >
        <X aria-hidden className="size-3.5" />
      </button>
      <Balao ancora={ancora} aberto={aberto} aoFechar={() => setAberto(false)} rotulo={`Filtro: ${titulo}`}>
        <ListaEscolha rotulo={titulo} itens={itens} escolhidos={escolhidos} aoMudar={aoMudar} />
      </Balao>
    </div>
  );
}

function NovoFiltro({
  campos,
  ativos,
  aoEscolher,
}: {
  campos: Record<CampoFiltro, { titulo: string; itens: Array<{ valor: string; rotulo: string }> }>;
  ativos: CampoFiltro[];
  aoEscolher: (c: CampoFiltro, v: string[]) => void;
}) {
  const [aberto, setAberto] = useState(false);
  const [campo, setCampo] = useState<CampoFiltro | null>(null);
  const ancora = useRef<HTMLButtonElement>(null);
  const livres = (Object.keys(campos) as CampoFiltro[]).filter((c) => !ativos.includes(c));
  if (livres.length === 0) return null;
  return (
    <>
      <button
        ref={ancora}
        type="button"
        aria-haspopup="dialog"
        aria-expanded={aberto}
        onClick={() => {
          setCampo(null);
          setAberto((a) => !a);
        }}
        className="flex h-8 items-center gap-1.5 rounded-full bg-texto/6 px-3 text-sm font-medium text-texto-suave transition-colors hover:bg-texto/10 hover:text-texto"
      >
        <ListFilter aria-hidden className="size-4" />
        Filtro
      </button>
      <Balao ancora={ancora} aberto={aberto} aoFechar={() => setAberto(false)} rotulo="Novo filtro">
        {campo === null ? (
          <div className="flex min-w-48 flex-col gap-0.5">
            {livres.map((c) => (
              <button
                key={c}
                type="button"
                onClick={() => setCampo(c)}
                className="flex h-9 items-center justify-between gap-3 rounded-lg px-2 text-left transition-colors hover:bg-texto/6"
              >
                {campos[c].titulo}
                <ChevronRight aria-hidden className="size-4 text-texto-fraco" />
              </button>
            ))}
          </div>
        ) : (
          <div className="anima-painel flex flex-col gap-1">
            <p className="px-2 pb-1 text-xs font-semibold tracking-wide text-texto-fraco uppercase">{campos[campo].titulo}</p>
            <ListaEscolha
              rotulo={campos[campo].titulo}
              itens={campos[campo].itens}
              escolhidos={[]}
              aoMudar={(v) => {
                aoEscolher(campo, v);
                setAberto(false);
              }}
            />
          </div>
        )}
      </Balao>
    </>
  );
}

function EscolherColunas({ visiveis, aoMudar }: { visiveis: string[]; aoMudar: (ids: string[]) => void }) {
  const [aberto, setAberto] = useState(false);
  const ancora = useRef<HTMLButtonElement>(null);
  return (
    <>
      <button
        ref={ancora}
        type="button"
        aria-haspopup="dialog"
        aria-expanded={aberto}
        onClick={() => setAberto((a) => !a)}
        className="ml-auto flex h-8 items-center gap-1.5 rounded-full px-3 text-sm font-medium text-texto-suave transition-colors hover:bg-texto/6 hover:text-texto max-md:hidden"
      >
        <Columns3 aria-hidden className="size-4" />
        Colunas
      </button>
      <Balao ancora={ancora} aberto={aberto} aoFechar={() => setAberto(false)} rotulo="Colunas" lado="abaixo-fim">
        <div className="flex min-w-56 flex-col">
          {COLUNAS.map((c) => (
            <div key={c.id} className="flex h-10 items-center justify-between gap-4 px-1">
              <span>{c.titulo}</span>
              <Interruptor
                rotulo={c.titulo}
                ligado={visiveis.includes(c.id)}
                aoMudar={(l) => aoMudar(COLUNAS.map((x) => x.id).filter((id) => (id === c.id ? l : visiveis.includes(id))))}
              />
            </div>
          ))}
        </div>
      </Balao>
    </>
  );
}

function AvatarPessoa({ l, className }: { l: { id: string; nome: string }; className?: string }) {
  return <Avatar nome={l.nome} login={l.id} matiz={null} simbolo={null} className={className} />;
}

/** Computador: tabela; setas para cima/baixo andam pelas linhas, Enter abre o perfil. */
function Tabela({
  linhas,
  colunas,
  carregando,
  ordem,
  aoOrdenar,
  cpf,
  em,
  selecao,
}: {
  linhas: PessoaLinha[];
  colunas: Coluna[];
  carregando: boolean;
  ordem: { campo: string; direcao: "asc" | "desc" };
  aoOrdenar: (c: string) => void;
  cpf: (l: PessoaLinha) => ReactNode;
  em: string | undefined;
  /** Sem permissão de editar, não há seleção. */
  selecao: ReturnType<typeof useSelecao> | null;
}) {
  const navigate = useNavigate();
  const corpo = useRef<HTMLTableSectionElement>(null);

  function teclas(e: KeyboardEvent) {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    const links = [...(corpo.current?.querySelectorAll<HTMLElement>("a[data-linha]") ?? [])];
    const i = links.indexOf(document.activeElement as HTMLElement);
    if (i < 0) return;
    e.preventDefault();
    links[Math.min(links.length - 1, Math.max(0, i + (e.key === "ArrowDown" ? 1 : -1)))]?.focus();
  }

  const cabecalho = (id: string, titulo: string, ordenavel: boolean) => {
    const ativa = ordem.campo === id;
    return (
      <th
        key={id}
        scope="col"
        aria-sort={ativa ? (ordem.direcao === "asc" ? "ascending" : "descending") : undefined}
        className="sticky top-16 z-10 px-3 py-2.5 text-left text-xs font-semibold tracking-wide text-texto-fraco uppercase first:pl-4"
      >
        {ordenavel ? (
          <button type="button" onClick={() => aoOrdenar(id)} className="group inline-flex items-center gap-1 uppercase hover:text-texto">
            {titulo}
            {ativa ? (
              ordem.direcao === "asc" ? (
                <ArrowUp aria-hidden className="size-3.5" />
              ) : (
                <ArrowDown aria-hidden className="size-3.5" />
              )
            ) : (
              <ArrowUp aria-hidden className="size-3.5 opacity-0 transition-opacity group-hover:opacity-50" />
            )}
          </button>
        ) : (
          titulo
        )}
      </th>
    );
  };

  return (
    <div className="rounded-3xl bg-superficie p-2 shadow-suave max-md:hidden">
      <table className="w-full border-separate border-spacing-0" aria-label="Pessoas" aria-busy={carregando || undefined}>
        <thead>
          <tr>
            {selecao && (
              <th scope="col" className="sticky top-16 z-10 w-10 py-1 pl-1">
                <CaixaSelecao
                  marcada={selecao.estadoCabecalho}
                  rotulo={`Selecionar todas as ${linhas.length} pessoas filtradas`}
                  aoMudar={(m) => selecao.todas(m)}
                />
              </th>
            )}
            {cabecalho("nome", "Nome", true)}
            {colunas.map((c) => cabecalho(c.id, c.titulo, !!c.ordenar))}
            <th aria-hidden className="w-8" />
          </tr>
        </thead>
        <tbody ref={corpo} onKeyDown={teclas}>
          {carregando
            ? Array.from({ length: 6 }, (_, i) => (
                <tr key={i} aria-hidden>
                  <td colSpan={colunas.length + (selecao ? 3 : 2)} className="px-3 py-2">
                    <div className="esqueleto h-9 rounded-xl" style={{ animationDelay: `${i * 80}ms` }} />
                  </td>
                </tr>
              ))
            : linhas.map((l, i) => (
                <tr
                  key={l.id}
                  onClick={(e) => {
                    if ((e.target as HTMLElement).closest("a, button")) return;
                    void navigate({ to: "/pessoas/$id", params: { id: l.id } });
                  }}
                  aria-selected={selecao ? selecao.marcada(l.id) : undefined}
                  className="anima-item group cursor-pointer"
                  style={{ "--i": i } as CSSProperties}
                >
                  {selecao && (
                    <td className={cn("rounded-l-2xl py-2 pl-1 transition-colors group-hover:bg-texto/4", selecao.marcada(l.id) && "bg-primaria-fundo group-hover:bg-primaria-fundo")}>
                      <CaixaSelecao marcada={selecao.marcada(l.id)} rotulo={`Selecionar ${l.nome}`} aoMudar={(m, e) => selecao.alternar(l.id, m, e.shiftKey)} />
                    </td>
                  )}
                  <td className={cn("py-2 pr-3 pl-2 transition-colors group-hover:bg-texto/4", !selecao && "rounded-l-2xl", selecao?.marcada(l.id) && "bg-primaria-fundo group-hover:bg-primaria-fundo")}>
                    <Link
                      to="/pessoas/$id"
                      params={{ id: l.id }}
                      search={em ? { em } : {}}
                      data-linha
                      className="flex items-center gap-3 rounded-xl outline-none focus-visible:ring-2 focus-visible:ring-foco"
                    >
                      <AvatarPessoa l={l} className="size-8 text-xs" />
                      <span className="flex min-w-0 flex-col">
                        <span className="truncate font-medium">{l.nome}</span>
                        {l.apelido && <span className="truncate text-xs text-texto-fraco">{l.apelido}</span>}
                      </span>
                    </Link>
                  </td>
                  {colunas.map((c) => (
                    <td
                      key={c.id}
                      className={cn("px-3 py-2 align-middle transition-colors group-hover:bg-texto/4", selecao?.marcada(l.id) && "bg-primaria-fundo group-hover:bg-primaria-fundo", c.className)}
                    >
                      {c.celula(l, { cpf })}
                    </td>
                  ))}
                  <td className={cn("rounded-r-2xl pr-2 text-texto-fraco transition-colors group-hover:bg-texto/4", selecao?.marcada(l.id) && "bg-primaria-fundo group-hover:bg-primaria-fundo")}>
                    <ChevronRight aria-hidden className="size-4 opacity-0 transition-all duration-200 group-hover:translate-x-0.5 group-hover:opacity-100" />
                  </td>
                </tr>
              ))}
        </tbody>
      </table>
    </div>
  );
}

/** Celular: cartões compactos com 3 campos e o botão de ligar. */
function Cartoes({ linhas, carregando, em }: { linhas: PessoaLinha[]; carregando: boolean; em: string | undefined }) {
  if (carregando) {
    return (
      <div aria-hidden className="flex flex-col gap-2 md:hidden">
        {Array.from({ length: 5 }, (_, i) => (
          <div key={i} className="esqueleto h-18 rounded-2xl" />
        ))}
      </div>
    );
  }
  return (
    <ul aria-label="Pessoas" className="flex flex-col gap-2 md:hidden">
      {linhas.map((l, i) => (
        <li key={l.id} className="anima-item flex items-center gap-2 rounded-2xl bg-superficie p-1.5 shadow-suave" style={{ "--i": i } as CSSProperties}>
          <Link
            to="/pessoas/$id"
            params={{ id: l.id }}
            search={em ? { em } : {}}
            className="flex min-w-0 flex-1 items-center gap-3 rounded-xl p-1.5 transition-transform duration-200 ease-mola active:scale-98"
          >
            <AvatarPessoa l={l} className="size-10" />
            <span className="flex min-w-0 flex-1 flex-col gap-0.5">
              <span className="flex items-center gap-2">
                <span className="truncate font-medium">{l.nome}</span>
                {l.matricula != null && <Matricula n={l.matricula} className="shrink-0 text-sm text-texto-fraco" />}
                {l.vinculo && <EtiquetaVinculo tipo={l.vinculo.tipo} className="h-5 px-1.5 text-2xs" />}
              </span>
              <span className="truncate text-sm text-texto-suave">
                {[l.cargo?.nome, l.equipe?.codigo].filter(Boolean).join(" · ") || "—"}
              </span>
              <SeloSituacao situacao={l.situacao} className="text-sm" />
            </span>
          </Link>
          {l.telefone && (
            <a
              href={`tel:${l.telefone.replace(/\D/g, "")}`}
              aria-label={`Ligar para ${l.nome}`}
              className="grid size-11 shrink-0 place-items-center rounded-full bg-primaria-fundo text-primaria transition-transform duration-200 ease-mola active:scale-90"
            >
              <Phone aria-hidden className="size-5" />
            </a>
          )}
        </li>
      ))}
    </ul>
  );
}

