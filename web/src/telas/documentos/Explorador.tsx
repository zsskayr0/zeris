// Documentos como explorador de arquivos, na tela toda e sem cartões. Home › Departamento › Equipe › Funcionário; na Home
// ficam também os documentos soltos (sem pessoa ou ainda a classificar). Clique seleciona (e abre o painel lateral, se
// ligado nas preferências), duplo clique ou Enter abre, botão direito mostra as ações, Backspace sobe um nível.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { ChevronRight, Download, EllipsisVertical, FileText, FileUp, Folder, FolderOpen, Inbox, Lock, PanelRight, RotateCcw, Search, SlidersHorizontal, Trash2, UserRound, X } from "lucide-react";
import { type KeyboardEvent, type MouseEvent, useEffect, useMemo, useRef, useState } from "react";
import {
  consultaAcervo,
  consultaFila,
  criarAClassificar,
  type DocumentoVista,
  enviarComProgresso,
  type FiltrosAcervo,
  paraLixeira,
  restaurar,
  urlBaixar,
} from "@/api/documentos";
import { consultaPessoas, type PessoaLinha } from "@/api/pessoas";
import { Previa } from "@/componentes/documentos/Previa";
import { Avatar } from "@/componentes/Avatar";
import { AreaArquivo } from "@/componentes/ui/arquivo";
import { Aviso } from "@/componentes/ui/aviso";
import { classeBotao } from "@/componentes/ui/botao";
import { ItemMenu, MenuNoPonto, SeparadorMenu } from "@/componentes/ui/menu";
import { formatarDataCurta } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { useTravaRolagem } from "@/lib/trava-rolagem";
import { usePreferencias } from "@/lib/usePreferencias";
import { cn } from "@/lib/utils";
import { TIPOS_CAPTURA } from "@/telas/Capturar";
import { type Caminho, documentosEm, type Pasta, subpastas, trilha } from "@/telas/documentos/arvore";
import { Detalhe, versaoAtual } from "@/telas/documentos/Detalhe";
import { type CampoFiltro, TelaFiltros, useGruposDeFiltro } from "@/telas/documentos/Filtros";

export type BuscaDocumentos = Caminho & { doc?: string | undefined };

type Item = { id: string; pasta: Pasta; doc?: undefined } | { id: string; doc: DocumentoVista; pasta?: undefined };

const naFila = (d: DocumentoVista) => d.estado === "a_classificar";
const toqueGrosso = () => globalThis.matchMedia?.("(pointer: coarse)").matches === true;

function baixar(d: DocumentoVista) {
  const a = document.createElement("a");
  a.href = urlBaixar(d.id, versaoAtual(d).n);
  a.download = "";
  a.click();
}

export function TelaExplorador() {
  const busca = useSearch({ strict: false }) as BuscaDocumentos;
  const navigate = useNavigate();
  const qc = useQueryClient();
  const { dep, eq, pessoa } = busca;
  const caminho = useMemo<Caminho>(() => ({ dep, eq, pessoa }), [dep, eq, pessoa]);

  const [filtros, setFiltros] = useState<FiltrosAcervo>({});
  const [texto, setTexto] = useState("");
  const [termo, setTermo] = useState("");
  const [filtrando, setFiltrando] = useState(false);
  const [selecionado, setSelecionado] = useState<string | null>(null);
  const [painel, setPainel] = useState<string | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number; item: Item } | null>(null);
  const [enviando, setEnviando] = useState(0);
  const [erroEnvio, setErroEnvio] = useState<string | null>(null);
  const grupos = useGruposDeFiltro();
  const { preferencias } = usePreferencias();

  // A busca vai ao servidor depois de uma pausa na digitação.
  useEffect(() => {
    const t = setTimeout(() => setTermo(texto.trim()), 250);
    return () => clearTimeout(t);
  }, [texto]);
  useEffect(() => {
    setSelecionado(null);
    setPainel(null);
  }, [dep, eq, pessoa]);

  const estado = filtros.estado ?? "ativo";
  const acervo = useQuery(consultaAcervo({ ...filtros, estado, busca: termo || undefined }));
  const fila = useQuery({ ...consultaFila, enabled: estado === "ativo" });
  const pessoas = useQuery(consultaPessoas({ visao: "todos" }));
  const lista = useMemo(() => pessoas.data ?? [], [pessoas.data]);

  // A fila não passa pelos filtros do servidor: categoria, origem e busca são conferidas aqui; os outros a escondem.
  const soltosDaFila = useMemo(() => {
    if (estado !== "ativo" || filtros.validade || filtros.situacao) return [];
    const t = termo.toLocaleLowerCase("pt-BR");
    return (fila.data?.itens ?? []).filter(
      (d) => (!filtros.categoria_id || d.categoria_id === filtros.categoria_id) && (!filtros.origem || d.origem === filtros.origem) && (!t || d.titulo.toLocaleLowerCase("pt-BR").includes(t)),
    );
  }, [estado, filtros, termo, fila.data]);
  const todos = useMemo(() => [...soltosDaFila, ...(acervo.data?.itens ?? []).filter((d) => !naFila(d))], [soltosDaFila, acervo.data]);

  const quantosFiltros = grupos.filter((g) => filtros[g.campo]).length;
  const procurando = !!termo || quantosFiltros > 0;
  const itens = useMemo<Item[]>(() => {
    const dentro = documentosEm(todos, lista, caminho);
    const arquivo = (d: DocumentoVista): Item => ({ id: d.id, doc: d });
    // Procurando, mostra os arquivos de todas as subpastas de uma vez.
    if (procurando) return dentro.map(arquivo);
    const pastas = subpastas(lista, todos, caminho).map((p): Item => ({ id: `pasta:${p.chave}`, pasta: p }));
    const soltos = pessoa ? dentro : !dep && !eq ? dentro.filter((d) => !d.pessoa_id) : [];
    return [...pastas, ...soltos.map(arquivo)];
  }, [todos, lista, caminho, procurando, dep, eq, pessoa]);

  const achar = (id: string | null | undefined) => (id ? todos.find((d) => d.id === id) : undefined);
  const noPainel = achar(painel);
  const naJanela = achar(busca.doc);

  function ir(destino: BuscaDocumentos, substituir = false) {
    void navigate({ to: "/documentos", search: destino, replace: substituir } as never);
  }
  const abrir = (item: Item) => (item.pasta ? ir(item.pasta.destino) : ir({ ...caminho, doc: item.id }));
  const subir = () => {
    const t = trilha(lista, caminho);
    if (t.length > 1) ir(t[t.length - 2]!.destino);
  };

  const mover = useMutation({
    mutationFn: (d: DocumentoVista) => (d.estado === "lixeira" ? restaurar(d.id, d.versao) : paraLixeira(d.id, d.versao)),
    onSuccess: () => void qc.invalidateQueries({ queryKey: ["documentos"] }),
  });

  async function enviar(arquivo: File) {
    setErroEnvio(null);
    setEnviando((n) => n + 1);
    try {
      const r = await enviarComProgresso(arquivo);
      await criarAClassificar({ arquivo_sha256: r.sha256, nome_original: arquivo.name, origem: "upload" }, crypto.randomUUID());
      void qc.invalidateQueries({ queryKey: ["documentos"] });
    } catch (e) {
      setErroEnvio(`${arquivo.name}: ${mensagemDeErro(e)}`);
    } finally {
      setEnviando((n) => n - 1);
    }
  }

  function teclas(e: KeyboardEvent) {
    const linhas = [...e.currentTarget.querySelectorAll<HTMLElement>("[data-item]")];
    const i = linhas.indexOf(document.activeElement as HTMLElement);
    if (e.key === "Backspace") subir();
    else if (i >= 0 && (e.key === "ArrowDown" || e.key === "ArrowUp")) linhas[Math.min(linhas.length - 1, Math.max(0, i + (e.key === "ArrowDown" ? 1 : -1)))]?.focus();
    else if (i >= 0 && e.key === "Enter") abrir(itens[i]!);
    else return;
    e.preventDefault();
  }

  function clicar(item: Item) {
    setSelecionado(item.id);
    // No toque não há duplo clique: um toque já abre.
    if (toqueGrosso()) return abrir(item);
    setPainel(item.doc && preferencias.documentos_painel ? item.id : null);
  }

  function menuDe(e: MouseEvent, item: Item) {
    e.preventDefault();
    setSelecionado(item.id);
    // Pela tecla de menu não há ponto de clique: usa o canto da linha.
    const r = e.currentTarget.getBoundingClientRect();
    setMenu({ x: e.clientX || r.left + 40, y: e.clientY || r.bottom, item });
  }

  const degraus = trilha(lista, caminho);
  const carregando = acervo.isPending || pessoas.isPending;
  const erro = acervo.error ?? pessoas.error ?? fila.error ?? mover.error;
  const mudarFiltro = (campo: CampoFiltro, valor: string | undefined) => setFiltros((f) => ({ ...f, [campo]: valor }));
  const limpar = () => {
    setFiltros({});
    setTexto("");
  };
  const atalho = "inline-flex h-9 items-center gap-2 rounded-lg px-3 text-sm font-medium text-texto-suave transition-colors hover:bg-texto/8 hover:text-texto";

  return (
    <div className="flex min-h-0 flex-col gap-2" style={{ height: "calc(100dvh - 5.5rem)" }}>
      <div className="flex flex-wrap items-center gap-2">
        <h1 className="mr-2 text-2xl font-bold tracking-tight">Documentos</h1>
        <label className="flex h-9 min-w-48 flex-1 items-center gap-2 rounded-lg bg-texto/6 px-3 focus-within:ring-2 focus-within:ring-foco">
          <Search aria-hidden className="size-4 shrink-0 text-texto-fraco" />
          <input
            type="search"
            aria-label="Buscar documento"
            placeholder={degraus.length > 1 ? `Buscar em ${degraus[degraus.length - 1]!.nome}` : "Buscar"}
            value={texto}
            onChange={(e) => setTexto(e.target.value)}
            className="min-w-0 flex-1 bg-transparent outline-none"
          />
        </label>
        <button type="button" aria-haspopup="dialog" onClick={() => setFiltrando(true)} className={cn(atalho, quantosFiltros > 0 && "text-primaria")}>
          <SlidersHorizontal aria-hidden className="size-4" />
          Filtros
          {quantosFiltros > 0 && <span className="rounded-full bg-primaria px-1.5 text-xs text-sobre-primaria">{quantosFiltros}</span>}
        </button>
        <Link to="/documentos/importacoes" className={atalho}>
          Importações
        </Link>
        <Link to="/documentos/cruzamento" className={atalho}>
          Cruzamento
        </Link>
        <Link to="/documentos/a-classificar" className={atalho}>
          <Inbox aria-hidden className="size-4" />
          A classificar
          {!!fila.data?.total && <span className="rounded-full bg-primaria px-1.5 text-xs text-sobre-primaria">{fila.data.total}</span>}
        </Link>
        <AreaArquivo accept={TIPOS_CAPTURA} multiplo compacto variante="primaria" rotuloBotao="Enviar" icone={FileUp} recusa="Esse tipo de arquivo não é aceito." aoEscolher={(f) => void enviar(f)} />
      </div>

      <div className="flex flex-wrap items-center gap-2 border-b border-texto/10 pb-2">
        <nav aria-label="Caminho" className="flex flex-wrap items-center gap-1 text-sm">
          {degraus.map((d, i) => (
            <span key={i} className="flex items-center gap-1">
              {i > 0 && <ChevronRight aria-hidden className="size-3.5 text-texto-fraco" />}
              <button
                type="button"
                aria-current={i === degraus.length - 1 ? "page" : undefined}
                onClick={() => ir(d.destino)}
                className={cn("rounded-md px-1.5 py-0.5 transition-colors hover:bg-texto/8", i === degraus.length - 1 ? "font-semibold" : "text-texto-suave")}
              >
                {d.nome}
              </button>
            </span>
          ))}
        </nav>
        {grupos.map((g) => {
          const o = g.opcoes.find((x) => x.valor === filtros[g.campo]);
          return (
            o && (
              <button key={g.campo} type="button" aria-label={`Tirar o filtro ${g.titulo}: ${o.rotulo}`} onClick={() => mudarFiltro(g.campo, undefined)} className="flex h-7 items-center gap-1 rounded-full bg-primaria-fundo px-2.5 text-xs font-medium text-primaria">
                {o.rotulo}
                <X aria-hidden className="size-3" />
              </button>
            )
          );
        })}
        <span aria-live="polite" className="ml-auto text-xs text-texto-fraco tabular-nums">
          {enviando > 0 ? `Enviando ${enviando}…` : carregando ? "Carregando…" : `${itens.length} ${itens.length === 1 ? "item" : "itens"}`}
          {acervo.data && acervo.data.total > acervo.data.itens.length && ` · mostrando ${acervo.data.itens.length} de ${acervo.data.total} documentos`}
        </span>
      </div>

      {(erro || erroEnvio) && <Aviso tom="perigo">{erroEnvio ?? mensagemDeErro(erro)}</Aviso>}

      <div className="flex min-h-0 flex-1 gap-3">
        <AreaArquivo
          accept={TIPOS_CAPTURA}
          multiplo
          rotuloBotao="Enviar arquivos"
          recusa="Esse tipo de arquivo não é aceito."
          aoEscolher={(f) => void enviar(f)}
          envolvente={{ className: "flex min-h-0 min-w-0 flex-1 flex-col rounded-xl", classeSobre: "bg-primaria-fundo outline-2 outline-dashed outline-primaria" }}
        >
          <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain" onKeyDown={teclas} onClick={(e) => e.target === e.currentTarget && setSelecionado(null)}>
            {carregando ? (
              <div aria-hidden className="esqueleto h-40 rounded-xl" />
            ) : itens.length === 0 ? (
              <p className="px-3 py-10 text-center text-texto-suave">{procurando ? "Nenhum documento com estes filtros." : "Pasta vazia."}</p>
            ) : (
              <table aria-label="Arquivos" className="w-full border-separate border-spacing-0 text-sm">
                <thead>
                  <tr className="text-left text-xs font-semibold tracking-wide text-texto-fraco uppercase">
                    <th scope="col" className="sticky top-0 border-b border-texto/10 bg-fundo px-2 py-1.5">Nome</th>
                    <th scope="col" className="sticky top-0 border-b border-texto/10 bg-fundo px-2 py-1.5 max-md:hidden">Tipo</th>
                    {procurando && <th scope="col" className="sticky top-0 border-b border-texto/10 bg-fundo px-2 py-1.5 max-lg:hidden">Funcionário</th>}
                    <th scope="col" className="sticky top-0 border-b border-texto/10 bg-fundo px-2 py-1.5 max-md:hidden">Data</th>
                    <th scope="col" className="sticky top-0 border-b border-texto/10 bg-fundo px-2 py-1.5 max-lg:hidden">Validade</th>
                    <th scope="col" aria-label="Ações" className="sticky top-0 w-10 border-b border-texto/10 bg-fundo" />
                  </tr>
                </thead>
                <tbody>
                  {itens.map((item) => (
                    <Linha
                      key={item.id}
                      item={item}
                      pessoas={lista}
                      procurando={procurando}
                      selecionado={selecionado === item.id}
                      aoClicar={() => clicar(item)}
                      aoAbrir={() => abrir(item)}
                      aoMenu={(e) => menuDe(e, item)}
                    />
                  ))}
                </tbody>
              </table>
            )}
          </div>
        </AreaArquivo>
        {noPainel && (
          <aside aria-label="Painel do documento" className="flex w-96 shrink-0 flex-col border-l border-texto/10 pl-3 max-lg:hidden">
            <button type="button" aria-label="Fechar painel" onClick={() => setPainel(null)} className="mb-1 grid size-7 shrink-0 place-items-center self-end rounded-md text-texto-fraco hover:bg-texto/8 hover:text-texto">
              <X aria-hidden className="size-4" />
            </button>
            <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain pb-2">
              <Conteudo key={`${noPainel.id}-${noPainel.versao}`} d={noPainel} />
            </div>
          </aside>
        )}
      </div>

      {menu && (
        <MenuNoPonto x={menu.x} y={menu.y} rotulo={`Ações de ${menu.item.doc ? menu.item.doc.titulo : menu.item.pasta.nome}`} aoFechar={() => setMenu(null)}>
          {menu.item.pasta ? (
            <>
              <ItemMenu icone={<FolderOpen aria-hidden className="size-4" />} aoEscolher={() => abrir(menu.item)}>
                Abrir
              </ItemMenu>
              {menu.item.pasta.tipo === "pessoa" && (
                <ItemMenu icone={<UserRound aria-hidden className="size-4" />} aoEscolher={() => void navigate({ to: "/pessoas/$id", params: { id: menu.item.pasta!.chave } } as never)}>
                  Abrir ficha
                </ItemMenu>
              )}
            </>
          ) : (
            <MenuDoArquivo
              d={menu.item.doc}
              aoAbrir={() => abrir(menu.item)}
              aoDetalhar={() => setPainel(menu.item.id)}
              aoMover={() => mover.mutate(menu.item.doc!)}
              aoIrParaPasta={() => {
                const p = lista.find((x) => x.id === menu.item.doc!.pessoa_id);
                if (!p) return;
                limpar();
                ir({ dep: p.departamento?.id ?? "sem", eq: p.equipe?.id ?? "sem", pessoa: p.id });
              }}
              aoFicha={() => void navigate({ to: "/pessoas/$id", params: { id: menu.item.doc!.pessoa_id! }, search: { aba: "documentos" } } as never)}
              aoClassificar={() => void navigate({ to: "/documentos/a-classificar" })}
            />
          )}
        </MenuNoPonto>
      )}

      {naJanela && <Janela d={naJanela} aoFechar={() => ir(caminho, true)} />}

      <TelaFiltros aberto={filtrando} grupos={grupos} filtros={filtros} aoMudar={mudarFiltro} aoLimpar={limpar} aoFechar={() => setFiltrando(false)} />
    </div>
  );
}

function Linha({
  item,
  pessoas,
  procurando,
  selecionado,
  aoClicar,
  aoAbrir,
  aoMenu,
}: {
  item: Item;
  pessoas: PessoaLinha[];
  procurando: boolean;
  selecionado: boolean;
  aoClicar: () => void;
  aoAbrir: () => void;
  aoMenu: (e: MouseEvent) => void;
}) {
  const { doc, pasta } = item;
  const nome = item.doc ? item.doc.titulo : item.pasta.nome;
  const pessoa = pasta?.tipo === "pessoa" ? pessoas.find((p) => p.id === pasta.chave) : undefined;
  const celula = "border-b border-texto/6 px-2 py-1.5";
  return (
    <tr onClick={aoClicar} onDoubleClick={aoAbrir} onContextMenu={aoMenu} aria-selected={selecionado} className={cn("cursor-default select-none", selecionado ? "*:bg-primaria-fundo" : "hover:*:bg-texto/4")}>
      <td className={cn(celula, "w-full max-w-0")}>
        <button type="button" data-item className="flex w-full min-w-0 items-center gap-3 rounded-md text-left outline-none focus-visible:ring-2 focus-visible:ring-foco">
          {pessoa ? (
            <Avatar nome={pessoa.nome} login={pessoa.id} matiz={null} simbolo={null} foto={null} className="size-7 shrink-0 text-2xs" />
          ) : pasta ? (
            <Folder aria-hidden className="size-7 shrink-0 fill-primaria/25 text-primaria" strokeWidth={1.5} />
          ) : doc.classe_sensibilidade !== "geral" ? (
            <Lock aria-label="Sensível" className="size-7 shrink-0 p-1 text-texto-suave" />
          ) : (
            <FileText aria-hidden className="size-7 shrink-0 p-0.5 text-texto-suave" strokeWidth={1.5} />
          )}
          <span className="truncate font-medium">{nome}</span>
          {doc && naFila(doc) && <span className="shrink-0 rounded-full bg-aviso/12 px-2 text-xs text-aviso">a classificar</span>}
        </button>
      </td>
      <td className={cn(celula, "whitespace-nowrap text-texto-suave max-md:hidden")}>{pasta ? `${pasta.documentos} ${pasta.documentos === 1 ? "documento" : "documentos"}` : naFila(doc) ? "—" : doc.categoria_nome}</td>
      {procurando && <td className={cn(celula, "whitespace-nowrap text-texto-suave max-lg:hidden")}>{doc?.pessoa_nome ?? "—"}</td>}
      <td className={cn(celula, "whitespace-nowrap text-texto-suave tabular-nums max-md:hidden")}>{doc?.data_referencia ? formatarDataCurta(doc.data_referencia) : "—"}</td>
      <td className={cn(celula, "whitespace-nowrap tabular-nums max-lg:hidden", doc?.vencido ? "text-perigo" : "text-texto-suave")}>
        {doc?.valido_ate ? `${formatarDataCurta(doc.valido_ate)}${doc.vencido ? " · vencido" : ""}` : "—"}
      </td>
      <td className="border-b border-texto/6 pr-1">
        <button
          type="button"
          aria-label={`Ações de ${nome}`}
          aria-haspopup="menu"
          onClick={(e) => {
            e.stopPropagation();
            aoMenu(e);
          }}
          onDoubleClick={(e) => e.stopPropagation()}
          className="grid size-7 place-items-center rounded-md text-texto-fraco hover:bg-texto/8 hover:text-texto"
        >
          <EllipsisVertical aria-hidden className="size-4" />
        </button>
      </td>
    </tr>
  );
}

function MenuDoArquivo({
  d,
  aoAbrir,
  aoDetalhar,
  aoMover,
  aoIrParaPasta,
  aoFicha,
  aoClassificar,
}: {
  d: DocumentoVista;
  aoAbrir: () => void;
  aoDetalhar: () => void;
  aoMover: () => void;
  aoIrParaPasta: () => void;
  aoFicha: () => void;
  aoClassificar: () => void;
}) {
  return (
    <>
      <ItemMenu icone={<FileText aria-hidden className="size-4" />} aoEscolher={aoAbrir}>
        Abrir
      </ItemMenu>
      <ItemMenu icone={<PanelRight aria-hidden className="size-4" />} aoEscolher={aoDetalhar}>
        Ver no painel
      </ItemMenu>
      <ItemMenu icone={<Download aria-hidden className="size-4" />} aoEscolher={() => baixar(d)}>
        Baixar
      </ItemMenu>
      {naFila(d) && (
        <ItemMenu icone={<Inbox aria-hidden className="size-4" />} aoEscolher={aoClassificar}>
          Classificar
        </ItemMenu>
      )}
      {d.pessoa_id && (
        <>
          <ItemMenu icone={<FolderOpen aria-hidden className="size-4" />} aoEscolher={aoIrParaPasta}>
            Ir para a pasta
          </ItemMenu>
          <ItemMenu icone={<UserRound aria-hidden className="size-4" />} aoEscolher={aoFicha}>
            Abrir ficha
          </ItemMenu>
        </>
      )}
      {!naFila(d) && (d.estado === "ativo" || d.estado === "lixeira") && (
        <>
          <SeparadorMenu />
          <ItemMenu icone={d.estado === "lixeira" ? <RotateCcw aria-hidden className="size-4" /> : <Trash2 aria-hidden className="size-4" />} perigo={d.estado === "ativo"} aoEscolher={aoMover}>
            {d.estado === "lixeira" ? "Restaurar" : "Para a lixeira"}
          </ItemMenu>
        </>
      )}
    </>
  );
}

/** O que o painel e a janela mostram: o documento completo ou, na fila, a prévia e o caminho para classificar. */
function Conteudo({ d, amplo = false }: { d: DocumentoVista; amplo?: boolean }) {
  if (!naFila(d)) return <Detalhe d={d} amplo={amplo} />;
  const v = versaoAtual(d);
  return (
    <div className="flex flex-col gap-3">
      <h2 className="truncate text-xl font-semibold">{d.titulo}</h2>
      <Previa key={`${d.id}-${v.n}`} documentoId={d.id} versao={v.n} mime={v.mime} nome={d.titulo} className={amplo ? "h-160" : "h-120"} />
      <Link to="/documentos/a-classificar" className={classeBotao({ variante: "primaria" })}>
        <Inbox aria-hidden className="size-4" />
        Classificar
      </Link>
    </div>
  );
}

/** A janela de abrir (duplo clique), no mesmo padrão da janela de Pessoas. O "voltar" do navegador a fecha. */
function Janela({ d, aoFechar }: { d: DocumentoVista; aoFechar: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  useTravaRolagem(true);
  useEffect(() => {
    if (!ref.current?.open) ref.current?.showModal();
    ref.current?.focus();
  }, []);
  return (
    <dialog
      ref={ref}
      tabIndex={-1}
      aria-label={d.titulo}
      onClose={aoFechar}
      onKeyDown={(e) => {
        // Um calendário ou seletor aberto dentro da janela trata o próprio Esc.
        if (e.key !== "Escape" || e.defaultPrevented) return;
        e.preventDefault();
        aoFechar();
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) aoFechar();
      }}
      className="dialogo janela m-auto w-full max-w-6xl overflow-hidden rounded-2xl border border-texto/10 bg-superficie p-0 text-texto shadow-elevada outline-none max-sm:max-w-full"
    >
      <div style={{ maxHeight: "calc(100dvh - 3rem)" }} className="flex flex-col">
        <div className="flex h-10 shrink-0 items-center gap-2 border-b border-texto/10 bg-superficie-elevada pr-1.5 pl-3.5">
          <FileText aria-hidden className="size-3.5 shrink-0 text-texto-fraco" />
          <span className="min-w-0 flex-1 truncate text-xs font-medium text-texto-suave">{d.titulo}</span>
          <button type="button" aria-label="Fechar" onClick={aoFechar} className="grid size-7 shrink-0 place-items-center rounded-md text-texto-fraco transition-colors hover:bg-texto/8 hover:text-texto">
            <X aria-hidden className="size-4" />
          </button>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain p-6">
          <Conteudo key={`${d.id}-${d.versao}`} d={d} amplo />
        </div>
      </div>
    </dialog>
  );
}
