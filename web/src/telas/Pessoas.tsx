import { useQuery } from "@tanstack/react-query";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { ArrowDown, ArrowUp, CalendarClock, ChevronRight, Columns3, Download, Eye, History, LayoutGrid, List, Phone, Search, UserRoundPlus, X } from "lucide-react";
import { type CSSProperties, type KeyboardEvent, type MouseEvent, type ReactNode, useEffect, useMemo, useRef, useState } from "react";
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
import { ChipAgendada, EtiquetaVinculo, Matricula, rotuloSituacao, SituacaoDaLinha } from "@/componentes/pessoas/etiquetas";
import { Aviso } from "@/componentes/ui/aviso";
import { Balao } from "@/componentes/ui/balao";
import { Botao } from "@/componentes/ui/botao";
import { Calendario } from "@/componentes/ui/data";
import { ChipFiltro, NovoFiltro } from "@/componentes/ui/filtros";
import { Interruptor } from "@/componentes/ui/interruptor";
import { Dica } from "@/componentes/ui/dica";
import { Segmentos } from "@/componentes/ui/segmentos";
import { normalizarBusca } from "@/componentes/ui/seletor";
import { mascararCpf } from "@/lib/cpf";
import { formatarData, formatarDataCurta, formatarDataExtenso, hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { NovaPessoa } from "@/telas/NovaPessoa";
import { Exportar } from "@/telas/pessoas/Exportar";
import { PainelPessoa } from "@/telas/pessoas/Painel";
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
  agrupar?: "plantao" | undefined;
  p?: string | undefined;
};

type Coluna = {
  id: string;
  titulo: string;
  padrao: boolean;
  ordenar?: (l: PessoaLinha) => string;
  celula: (l: PessoaLinha, extra: { cpf: (l: PessoaLinha) => ReactNode }) => ReactNode;
  className?: string;
  /** Some quando o painel aperta a tabela. */
  cede?: string;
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
      <span className="flex max-w-40 min-w-0 flex-col items-start gap-1 2xl:max-w-64">
        <span className="max-w-full truncate">{l.cargo?.nome ?? "—"}</span>
        {l.agendadas.map((a) => (
          <ChipAgendada key={`${a.campo}-${a.a_partir_de}`} a={a} />
        ))}
      </span>
    ),
    className: "min-w-24",
  },
  {
    id: "situacao",
    titulo: "Situação",
    padrao: true,
    ordenar: (l) => rotuloSituacao(l.situacao),
    celula: (l) => <SituacaoDaLinha situacao={l.situacao} afastamento={l.afastamento} />,
  },
  {
    id: "equipe",
    titulo: "Plantão",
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
    celula: (l) => <span className="tabular-nums">{l.a_confirmar.includes("admissao") ? "a confirmar" : formatarDataCurta(l.vinculo?.inicio)}</span>,
    cede: "@max-3xl:hidden",
  },
  {
    id: "telefone",
    titulo: "Telefone",
    padrao: true,
    celula: (l) => <span className="whitespace-nowrap tabular-nums">{l.telefone ?? "—"}</span>,
    cede: "@max-4xl:hidden",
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

const VISOES: Visao[] = ["equipe_atual", "afastados", "externos", "desligados", "todos"];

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

  // Abrir empilha no histórico (o "voltar" fecha o painel); trocar de pessoa substitui.
  const aberta = busca.aba === "quadro" ? undefined : busca.p;
  const abrir = (id: string) => mudar({ p: id }, !!busca.p);
  const fechar = () => mudar({ p: undefined });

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

  const acoesDaTabela = (
    <>
      <EscolherColunas visiveis={colunas.map((c) => c.id)} aoMudar={(ids) => mudar({ colunas: ids })} />
      <Dica texto="Exportar" lado="abaixo-fim">
        <button
          type="button"
          aria-label="Exportar"
          aria-haspopup="dialog"
          onClick={() => setExportando(true)}
          className="grid size-9 place-items-center rounded-full text-texto-suave transition-colors hover:bg-texto/6 hover:text-texto max-md:ml-auto"
        >
          <Download aria-hidden className="size-4.5" />
        </button>
      </Dica>
    </>
  );

  return (
    <div className="flex items-start gap-4">
    <div className="flex min-w-0 flex-1 flex-col gap-3">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-baseline gap-3">
          <h1 className="text-3xl font-bold tracking-tight">Pessoas</h1>
          <p aria-live="polite" className="text-texto-suave tabular-nums">
            {pessoas.isPending ? "Carregando…" : `${linhas.length} ${linhas.length === 1 ? "pessoa" : "pessoas"}`}
          </p>
        </div>
        <div className="flex items-center gap-2">
          {/* Com o painel aberto a linha dos filtros fica curta: Colunas e Exportar sobem para junto do Novo. */}
          {aberta && acoesDaTabela}
          <Botao onClick={() => mudar({ novo: true }, false)}>
            <UserRoundPlus aria-hidden className="size-4.5" />
            Novo
          </Botao>
        </div>
      </div>

      {busca.aba === "quadro" ? (
        <>
          <div className="flex flex-wrap items-center gap-2">
        <Segmentos
          rotulo="Lista ou quadro"
          opcoes={[
            { valor: "lista", rotulo: "Lista", icone: <List aria-hidden className="size-4" /> },
            { valor: "quadro", rotulo: "Quadro", icone: <LayoutGrid aria-hidden className="size-4" /> },
          ]}
          valor={busca.aba ?? "lista"}
          aoMudar={(a) => mudar({ aba: a === "quadro" ? "quadro" : undefined })}
          soIcone
        />
          </div>
          <Quadro
            filtroEm={<SituacaoEm em={em} aoMudar={(d) => mudar({ em: d === hj ? undefined : d })} rotulo="Quadro em" />}
            em={em ?? hj}
            visao={busca.quadro ?? "colunas"}
            aoMudarVisao={(v) => mudar({ quadro: v === "organograma" ? v : undefined })}
            agrupar={busca.agrupar ?? "departamento"}
            aoMudarAgrupar={(a) => mudar({ agrupar: a === "plantao" ? a : undefined })}
          />
        </>
      ) : (
        <>
      <div className="flex flex-wrap items-center gap-2">
        <Segmentos
          rotulo="Lista ou quadro"
          opcoes={[
            { valor: "lista", rotulo: "Lista", icone: <List aria-hidden className="size-4" /> },
            { valor: "quadro", rotulo: "Quadro", icone: <LayoutGrid aria-hidden className="size-4" /> },
          ]}
          valor={busca.aba ?? "lista"}
          aoMudar={(a) => mudar({ aba: a === "quadro" ? "quadro" : undefined })}
          soIcone
        />
        <Segmentos
          rotulo="Visão"
          opcoes={VISOES.map((v) => ({ valor: v, rotulo: ROTULO_VISAO[v] }))}
          valor={visao}
          aoMudar={(v) => mudar({ visao: v === "equipe_atual" ? undefined : v })}
          className="max-md:w-full"
        />
        <SituacaoEm em={em} aoMudar={(d) => mudar({ em: d === hj ? undefined : d })} />
        <div className="flex h-10 min-w-28 flex-1 items-center gap-2 rounded-xl bg-texto/6 px-3 transition-colors focus-within:bg-texto/10">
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
        {!aberta && acoesDaTabela}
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
            aberta={aberta}
            aoAbrir={abrir}
            linhas={linhas}
            colunas={colunas}
            carregando={pessoas.isPending}
            ordem={{ campo: campoOrdem, direcao }}
            aoOrdenar={(c) => mudar({ ordem: c === campoOrdem && direcao === "asc" ? `${c}:desc` : c === "nome" ? undefined : `${c}:asc` })}
            cpf={celulaCpf}
            em={em}
            selecao={podeEditar && !pessoas.isPending ? selecao : null}
          />
          <Cartoes linhas={linhas} carregando={pessoas.isPending} em={em} aoAbrir={abrir} />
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
      {aberta && <PainelPessoa id={aberta} em={em} aoFechar={fechar} />}
    </div>
  );
}

/** "Situação em [data]": reconstrói a tabela numa data passada. */
function SituacaoEm({ em, aoMudar, rotulo = "Situação em" }: { em: string | undefined; aoMudar: (d: string) => void; rotulo?: string }) {
  const [aberto, setAberto] = useState(false);
  const ancora = useRef<HTMLButtonElement>(null);
  return (
    <>
      <Dica texto={rotulo} lado="abaixo-inicio">
        <button
          ref={ancora}
          type="button"
          aria-label={`${rotulo}: ${em ? formatarData(em) : "hoje"}`}
          aria-haspopup="dialog"
          aria-expanded={aberto}
          onClick={() => setAberto((a) => !a)}
          className={cn(
            "flex h-10 items-center gap-2 rounded-xl px-3 font-medium transition-colors",
            em ? "bg-info-fundo text-info" : "bg-texto/6 text-texto-suave hover:bg-texto/10 hover:text-texto",
          )}
        >
          <CalendarClock aria-hidden className="size-4.5" strokeWidth={1.75} />
          <span className="tabular-nums">{em ? formatarData(em) : "hoje"}</span>
        </button>
      </Dica>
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
    equipe: { titulo: "Plantão", itens: (equipes ?? []).map((e) => ({ valor: e.id, rotulo: e.codigo })) },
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


function EscolherColunas({ visiveis, aoMudar }: { visiveis: string[]; aoMudar: (ids: string[]) => void }) {
  const [aberto, setAberto] = useState(false);
  const ancora = useRef<HTMLButtonElement>(null);
  return (
    <>
      <Dica texto="Colunas" lado="abaixo-fim">
        <button
          ref={ancora}
          type="button"
          aria-label="Colunas"
          aria-haspopup="dialog"
          aria-expanded={aberto}
          onClick={() => setAberto((a) => !a)}
          className="grid size-9 place-items-center rounded-full text-texto-suave transition-colors hover:bg-texto/6 hover:text-texto max-md:hidden"
        >
          <Columns3 aria-hidden className="size-4.5" />
        </button>
      </Dica>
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

/** Clique simples abre o painel; Ctrl, Cmd, Shift ou o botão do meio seguem o link para a ficha. */
const cliqueSimples = (e: MouseEvent) => e.button === 0 && !(e.ctrlKey || e.metaKey || e.shiftKey || e.altKey);

/** Computador: tabela; setas para cima/baixo andam pelas linhas, Enter abre o painel da pessoa. */
function Tabela({
  aberta,
  aoAbrir,
  linhas,
  colunas,
  carregando,
  ordem,
  aoOrdenar,
  cpf,
  em,
  selecao,
}: {
  /** Pessoa aberta no painel. */
  aberta: string | undefined;
  aoAbrir: (id: string) => void;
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
  const corpo = useRef<HTMLTableSectionElement>(null);
  const cartao = useRef<HTMLDivElement>(null);
  const [espaco, setEspaco] = useState(160);
  // Distância do cartão ao topo da página (independe da rolagem); refeita quando a janela ou o conteúdo acima mudam.
  useEffect(() => {
    const medir = () => {
      const c = cartao.current;
      if (c) setEspaco(Math.round(c.getBoundingClientRect().top + window.scrollY));
    };
    medir();
    const ro = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(medir);
    ro?.observe(document.body);
    window.addEventListener("resize", medir);
    return () => {
      ro?.disconnect();
      window.removeEventListener("resize", medir);
    };
  }, []);

  function teclas(e: KeyboardEvent) {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    const links = [...(corpo.current?.querySelectorAll<HTMLElement>("a[data-linha]") ?? [])];
    const i = links.indexOf(document.activeElement as HTMLElement);
    if (i < 0) return;
    e.preventDefault();
    links[Math.min(links.length - 1, Math.max(0, i + (e.key === "ArrowDown" ? 1 : -1)))]?.focus();
  }

  const cabecalho = (id: string, titulo: string, ordenavel: boolean, cede?: string) => {
    const ativa = ordem.campo === id;
    return (
      <th
        key={id}
        scope="col"
        aria-sort={ativa ? (ordem.direcao === "asc" ? "ascending" : "descending") : undefined}
        className={cn("sticky top-0 z-10 border-b border-texto/10 bg-fundo px-2 py-2 text-left text-xs font-semibold tracking-wide text-texto-fraco uppercase first:pl-4", aberta && cede)}
      >
        {ordenavel ? (
          <button type="button" onClick={() => aoOrdenar(id)} className="group relative inline-flex items-center gap-1 uppercase hover:text-texto">
            {titulo}
            {ativa ? (
              ordem.direcao === "asc" ? (
                <ArrowUp aria-hidden className="size-3.5" />
              ) : (
                <ArrowDown aria-hidden className="size-3.5" />
              )
            ) : (
              <ArrowUp aria-hidden className="absolute left-full ml-1 size-3.5 opacity-0 transition-opacity group-hover:opacity-50" />
            )}
          </button>
        ) : (
          titulo
        )}
      </th>
    );
  };

  return (
    // O cartão é o contêiner de rolagem: a altura é o que sobra da janela abaixo dele, então o cabeçalho (sticky top-0)
    // nunca depende da altura da barra do topo, do zoom ou do conteúdo acima.
    <div
      ref={cartao}
      style={{ maxHeight: `max(14rem, calc(100dvh - ${espaco}px - 1.5rem))` }}
      className="@container min-w-0 scroll-pt-10 overflow-auto overscroll-contain max-md:hidden"
    >
      <table className="w-full border-separate border-spacing-0" aria-label="Pessoas" aria-busy={carregando || undefined}>
        <thead>
          <tr>
            {selecao && (
              <th scope="col" className="sticky top-0 z-10 border-b border-texto/10 bg-fundo w-10 py-1 pl-1">
                <CaixaSelecao
                  marcada={selecao.estadoCabecalho}
                  rotulo={`Selecionar todas as ${linhas.length} pessoas filtradas`}
                  aoMudar={(m) => selecao.todas(m)}
                />
              </th>
            )}
            {cabecalho("nome", "Nome", true)}
            {colunas.map((c) => cabecalho(c.id, c.titulo, !!c.ordenar, c.cede))}
            <th aria-hidden className="sticky top-0 z-10 border-b border-texto/10 bg-fundo w-8 max-2xl:hidden" />
          </tr>
        </thead>
        <tbody ref={corpo} onKeyDown={teclas}>
          {carregando
            ? Array.from({ length: 6 }, (_, i) => (
                <tr key={i} aria-hidden>
                  <td colSpan={colunas.length + (selecao ? 3 : 2)} className="px-3 py-1.5">
                    <div className="esqueleto h-8 rounded-xl" style={{ animationDelay: `${i * 80}ms` }} />
                  </td>
                </tr>
              ))
            : linhas.map((l, i) => (
                <tr
                  key={l.id}
                  onClick={(e) => {
                    if ((e.target as HTMLElement).closest("a, button")) return;
                    aoAbrir(l.id);
                  }}
                  aria-current={aberta === l.id ? "true" : undefined}
                  aria-selected={selecao ? selecao.marcada(l.id) : undefined}
                  className={cn("anima-item group cursor-pointer", aberta === l.id && "*:bg-primaria-fundo!")}
                  style={{ "--i": i } as CSSProperties}
                >
                  {selecao && (
                    <td className={cn("border-b border-texto/6 py-1.5 pl-1 transition-colors group-hover:bg-texto/4", selecao.marcada(l.id) && "bg-primaria-fundo group-hover:bg-primaria-fundo")}>
                      <CaixaSelecao marcada={selecao.marcada(l.id)} rotulo={`Selecionar ${l.nome}`} aoMudar={(m, e) => selecao.alternar(l.id, m, e.shiftKey)} />
                    </td>
                  )}
                  <td className={cn("w-full min-w-40 max-w-0 border-b border-texto/6 py-1.5 pr-3 pl-2 transition-colors group-hover:bg-texto/4", selecao?.marcada(l.id) && "bg-primaria-fundo group-hover:bg-primaria-fundo")}>
                    <Link
                      to="/pessoas/$id"
                      params={{ id: l.id }}
                      search={em ? { em } : {}}
                      data-linha
                      onClick={(e) => {
                        if (!cliqueSimples(e)) return;
                        e.preventDefault();
                        aoAbrir(l.id);
                      }}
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
                      className={cn("border-b border-texto/6 px-2 py-1.5 align-middle transition-colors group-hover:bg-texto/4", selecao?.marcada(l.id) && "bg-primaria-fundo group-hover:bg-primaria-fundo", c.className, aberta && c.cede)}
                    >
                      {c.celula(l, { cpf })}
                    </td>
                  ))}
                  <td className={cn("border-b border-texto/6 pr-2 text-texto-fraco transition-colors group-hover:bg-texto/4 max-2xl:hidden", selecao?.marcada(l.id) && "bg-primaria-fundo group-hover:bg-primaria-fundo")}>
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
function Cartoes({ linhas, carregando, em, aoAbrir }: { linhas: PessoaLinha[]; carregando: boolean; em: string | undefined; aoAbrir: (id: string) => void }) {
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
            onClick={(e) => {
              if (!cliqueSimples(e)) return;
              e.preventDefault();
              aoAbrir(l.id);
            }}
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
              <SituacaoDaLinha situacao={l.situacao} afastamento={l.afastamento} className="text-sm" />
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

