import { useQuery } from "@tanstack/react-query";
import { lazyRouteComponent, useNavigate, useSearch } from "@tanstack/react-router";
import {
  ArrowLeft,
  BriefcaseBusiness,
  Building2,
  CalendarOff,
  CalendarSync,
  ChevronLeft,
  ChevronRight,
  Coins,
  Handshake,
  Landmark,
  type LucideIcon,
  Palette,
  ServerCog,
  Settings,
  Tags,
  UserRound,
  ReceiptText, UsersRound,
  X,
} from "lucide-react";
import { type ComponentType, Suspense, useEffect, useMemo, useRef, useState } from "react";
import { consultaEu } from "@/api/consultas";
import { buscarConfiguracoes, type Resultado } from "@/lib/busca-config";
import { useTravaRolagem } from "@/lib/trava-rolagem";
import { cn } from "@/lib/utils";
import { CampoBusca, ResultadosBusca } from "@/telas/BuscaConfiguracoes";

const TelaAparencia = lazyRouteComponent(() => import("@/telas/Aparencia"), "TelaAparencia");
const TelaEquipes = lazyRouteComponent(() => import("@/telas/Cadastros"), "TelaEquipes");
const TelaCargos = lazyRouteComponent(() => import("@/telas/cargos/TelaCargos"), "TelaCargos");
const TelaFeriados = lazyRouteComponent(() => import("@/telas/CadastrosEscala"), "TelaFeriados");
const TelaDepartamentos = lazyRouteComponent(() => import("@/telas/CadastrosVinculo"), "TelaDepartamentos");
const TelaSindicatos = lazyRouteComponent(() => import("@/telas/CadastrosVinculo"), "TelaSindicatos");
const TelaConta = lazyRouteComponent(() => import("@/telas/Conta"), "TelaConta");
const TelaEstadoSistema = lazyRouteComponent(() => import("@/telas/EstadoSistema"), "TelaEstadoSistema");
const TelaRubricas = lazyRouteComponent(() => import("@/telas/folha/Rubricas"), "TelaRubricas");
const TelaFornecedores = lazyRouteComponent(() => import("@/telas/ocorrencias/Configuracoes"), "TelaFornecedores");
const TelaTiposOcorrencia = lazyRouteComponent(() => import("@/telas/ocorrencias/Configuracoes"), "TelaTiposOcorrencia");
const TelaValores = lazyRouteComponent(() => import("@/telas/ocorrencias/Configuracoes"), "TelaValores");
const TelaUsuarios = lazyRouteComponent(() => import("@/telas/Usuarios"), "TelaUsuarios");

export const SECOES = [
  "perfil",
  "aparencia",
  "usuarios",
  "cargos",
  "equipes",
  "feriados",
  "departamentos",
  "sindicatos",
  "tipos-ocorrencia",
  "fornecedores",
  "valores",
  "rubricas",
  "sistema",
] as const;
export type Secao = (typeof SECOES)[number];
/** `indice` é a lista de seções, a primeira tela no celular; no computador, abre a Aparência. */
export type Destino = Secao | "indice";

type Item = { id: Secao; rotulo: string; grupo: string; Icone: LucideIcon; Tela: ComponentType };
type Grupo = { titulo: string; itens: Item[] };

/**
 * O Perfil no topo (quem eu sou) e, abaixo, as configurações. Ocorrências (tipos, fornecedores) e Pagamentos (valores) para
 * quem edita dados; Instituição (usuários, cadastros, sistema) só para quem administra. Sempre pelas capacidades.
 */
function montarGrupos(administra: boolean, edita: boolean): Grupo[] {
  const item = (id: Secao, rotulo: string, grupo: string, Icone: LucideIcon, Tela: Item["Tela"]): Item => ({
    id,
    rotulo,
    grupo,
    Icone,
    Tela,
  });
  return [
    { titulo: "", itens: [item("perfil", "Perfil", "", UserRound, TelaConta)] },
    { titulo: "Preferências", itens: [item("aparencia", "Aparência", "Preferências", Palette, TelaAparencia)] },
    ...(edita
      ? [
          {
            titulo: "Ocorrências",
            itens: [
              item("tipos-ocorrencia", "Tipos de ocorrência", "Ocorrências", Tags, TelaTiposOcorrencia),
              item("fornecedores", "Fornecedores", "Ocorrências", Handshake, TelaFornecedores),
            ],
          },
          {
            titulo: "Pagamentos",
            itens: [
              item("valores", "Valores", "Pagamentos", Coins, TelaValores),
              // As rubricas, só a Direção muda.
              ...(administra ? [item("rubricas", "Rubricas da folha", "Pagamentos", ReceiptText, TelaRubricas)] : []),
            ],
          },
        ]
      : []),
    ...(administra
      ? [
          {
            titulo: "Instituição",
            itens: [
              item("usuarios", "Usuários", "Instituição", UsersRound, TelaUsuarios),
              item("cargos", "Cargos", "Instituição", BriefcaseBusiness, TelaCargos),
              item("equipes", "Plantões", "Instituição", CalendarSync, TelaEquipes),
              item("feriados", "Feriados", "Instituição", CalendarOff, TelaFeriados),
              item("departamentos", "Departamentos", "Instituição", Building2, TelaDepartamentos),
              item("sindicatos", "Sindicatos", "Instituição", Landmark, TelaSindicatos),
              item("sistema", "Sistema", "Instituição", ServerCog, TelaEstadoSistema),
            ],
          },
        ]
      : []),
  ];
}

/** Abre e fecha a janela mexendo só no `?config=` da URL (a tela de baixo continua onde está). */
export function useConfiguracoes() {
  const navigate = useNavigate();
  return {
    /** Abrir empilha uma entrada no histórico: o "voltar" do navegador fecha a janela. */
    abrir: (destino: Destino) =>
      void navigate({ to: ".", search: (s: Record<string, unknown>) => ({ ...s, config: destino }) } as never),
    /** Trocar de seção e fechar substituem a entrada, para o "voltar" não passear pelas seções. */
    trocar: (destino: Destino) =>
      void navigate({ to: ".", search: (s: Record<string, unknown>) => ({ ...s, config: destino }), replace: true } as never),
    fechar: () =>
      void navigate({ to: ".", search: ({ config: _, ...s }: Record<string, unknown>) => s, replace: true } as never),
  };
}

/** Tempo da animação de saída (`.config-camada[data-saindo]` em styles.css). */
const DURACAO_SAIDA = 240;

/** Ao chegar pela busca, rola até a opção e a destaca por um instante. A tela pode ainda estar carregando. */
function useDestacarOpcao(raiz: HTMLElement | null, alvo: { ancora: string } | null) {
  useEffect(() => {
    if (!raiz || !alvo?.ancora) return;
    let tentativas = 0;
    const procurar = window.setInterval(() => {
      const el = raiz.querySelector<HTMLElement>(`[data-config="${alvo.ancora}"]`);
      if (!el && ++tentativas < 30) return;
      window.clearInterval(procurar);
      if (!el) return;
      el.scrollIntoView?.({ behavior: "smooth", block: "center" });
      const aceso = "color-mix(in oklab, var(--color-primaria) 22%, transparent)";
      el.animate?.([{ backgroundColor: aceso }, { backgroundColor: aceso, offset: 0.6 }, { backgroundColor: "transparent" }], {
        duration: 2200,
        easing: "ease-out",
      });
    }, 100);
    return () => window.clearInterval(procurar);
  }, [raiz, alvo]);
}

/**
 * Configurações (D26): janela flutuante sobre a tela atual, com véu desfocado; barra lateral com
 * busca e grupos, conteúdo com rolagem própria. No celular, folha de tela inteira: primeiro a lista, depois a seção.
 * A camada é um `<dialog>` modal (foco preso e devolvido); o véu e a janela são nossos, para animar entrada e saída.
 */
export function JanelaConfiguracoes() {
  const { config } = useSearch({ strict: false }) as { config?: string };
  const { data: eu } = useQuery(consultaEu);
  const { trocar, fechar } = useConfiguracoes();
  const aberto = config !== undefined && !!eu;

  // Durante a saída a URL já não tem `?config=`: a janela continua mostrando o que mostrava.
  const ultimo = useRef(config);
  if (config !== undefined) ultimo.current = config;
  const destino = ultimo.current;

  const [fase, setFase] = useState<"fechada" | "aberta">("fechada");
  const montada = aberto || fase === "aberta";
  const saindo = !aberto && montada;
  useTravaRolagem(montada);

  const [consulta, setConsulta] = useState("");
  const [destacar, setDestacar] = useState<{ ancora: string } | null>(null);
  const camada = useRef<HTMLDialogElement>(null);
  const janela = useRef<HTMLDivElement>(null);
  const [conteudo, setConteudo] = useState<HTMLDivElement | null>(null);

  const administra = eu?.capacidades.administrar_plataforma === true;
  const edita = eu?.capacidades.editar_dados === true;
  const grupos = useMemo(() => montarGrupos(administra, edita), [administra, edita]);
  const resultados = useMemo(() => buscarConfiguracoes(consulta, grupos.flatMap((g) => g.itens)), [consulta, grupos]);
  // Link direto para uma seção fora do menu desta pessoa: a seção abre e mostra a recusa do servidor (a interface
  // não deduz permissão). Nome desconhecido (inclusive o antigo `conta`): abre no Perfil.
  const todas = montarGrupos(true, true).flatMap((g) => g.itens);
  const atual = todas.find((i) => i.id === (destino === "indice" ? "aparencia" : destino)) ?? todas[0]!;
  const naLista = destino === "indice";

  useDestacarOpcao(conteudo, destacar);

  useEffect(() => {
    const d = camada.current;
    if (!d) return;
    if (aberto) {
      if (!d.open) {
        d.showModal();
        // O foco começa na janela (e não na busca, que abriria o teclado no celular).
        janela.current?.focus();
      }
      setFase("aberta");
      return;
    }
    const encerrar = () => {
      if (d.open) d.close();
      setFase("fechada");
      setConsulta("");
      setDestacar(null);
    };
    if (!d.open || document.documentElement.dataset.movimento === "reduzido") {
      encerrar();
      return;
    }
    const espera = window.setTimeout(encerrar, DURACAO_SAIDA);
    return () => window.clearTimeout(espera);
  }, [aberto]);

  const ir = (id: Secao) => {
    setDestacar(null);
    trocar(id);
  };
  const abrirResultado = (r: Resultado<Item>) => {
    trocar(r.secao.id);
    setDestacar({ ancora: r.ancora });
  };

  return (
    <dialog
      ref={camada}
      aria-label="Configurações"
      data-saindo={saindo || undefined}
      // O React propaga eventos dos diálogos de dentro (convidar, gerenciar) até aqui: só os desta camada contam.
      onKeyDown={(e) => {
        if (e.key !== "Escape" || e.defaultPrevented) return;
        if ((e.target as HTMLElement).closest("dialog") !== e.currentTarget) return;
        e.preventDefault();
        fechar();
      }}
      onCancel={(e) => {
        if (e.target !== e.currentTarget) return;
        e.preventDefault();
        fechar();
      }}
      onClose={(e) => e.target === e.currentTarget && aberto && fechar()}
      className="config-camada text-texto"
    >
      {montada && (
        <>
          <div aria-hidden className="config-veu" onClick={fechar} />
          <div ref={janela} tabIndex={-1} className="config-janela flex flex-col overflow-hidden bg-fundo shadow-nav outline-none">
            <header className="flex h-9 shrink-0 items-center gap-2 border-b border-borda bg-superficie pr-1.5 pl-3.5 max-md:hidden">
              <Settings aria-hidden className="size-3.5 shrink-0 text-texto-fraco" strokeWidth={1.75} />
              <span className="min-w-0 flex-1 truncate text-xs font-medium text-texto-suave">Configurações</span>
              <button
                type="button"
                onClick={fechar}
                aria-label="Fechar configurações"
                className="grid size-7 place-items-center rounded-md text-texto-fraco transition-colors hover:bg-superficie-forte hover:text-texto"
              >
                <X aria-hidden className="size-4" strokeWidth={1.75} />
              </button>
            </header>

            <div className="flex min-h-0 flex-1">
              <div
                className={cn(
                  "flex w-64 shrink-0 flex-col border-r border-borda bg-superficie/60 max-md:w-full max-md:border-r-0 max-md:bg-fundo",
                  !naLista && "max-md:hidden",
                )}
              >
                <div className="area-segura-superior flex items-center gap-1 px-3 md:hidden">
                  <button
                    type="button"
                    onClick={fechar}
                    aria-label="Fechar configurações"
                    className="grid size-10 place-items-center rounded-full active:bg-superficie-forte"
                  >
                    <ArrowLeft aria-hidden className="size-5" />
                  </button>
                  <h2 className="font-display text-xl">Configurações</h2>
                </div>
                <CampoBusca
                  valor={consulta}
                  aoMudar={setConsulta}
                  aoConfirmar={() => resultados[0] && abrirResultado(resultados[0])}
                  className="mx-2 mt-3 mb-2 shrink-0 max-md:mx-4 max-md:mb-4"
                />
                {consulta.trim() ? (
                  <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-2 pb-4 max-md:px-4">
                    <ResultadosBusca resultados={resultados} aoAbrir={abrirResultado} />
                  </div>
                ) : (
                  <nav aria-label="Seções das configurações" className="min-h-0 flex-1 overflow-y-auto overscroll-contain px-2 pt-1 pb-4 max-md:px-4">
                    {grupos.map((g) => (
                      <div key={g.titulo} className="mb-4 max-md:mb-6">
                        {g.titulo && (
                          <p className="mb-1 px-3 text-2xs font-semibold tracking-wide text-texto-fraco uppercase max-md:mb-2 max-md:px-0 max-md:text-xs">
                            {g.titulo}
                          </p>
                        )}
                        <div className="flex flex-col max-md:divide-y max-md:divide-borda max-md:rounded-2xl max-md:bg-superficie">
                          {g.itens.map(({ id, rotulo, Icone }) => {
                            const ativo = id === atual.id;
                            return (
                              <button
                                key={id}
                                type="button"
                                aria-current={ativo ? "page" : undefined}
                                onClick={() => ir(id)}
                                className={cn(
                                  "flex items-center gap-2.5 rounded-md px-3 py-1.5 text-left transition-colors max-md:gap-3 max-md:rounded-none max-md:px-4 max-md:py-3.5 max-md:first:rounded-t-2xl max-md:last:rounded-b-2xl",
                                  // Na lista (`indice`), o computador já mostra a Aparência ao lado: marca ela.
                                  id === atual.id
                                    ? "md:bg-superficie-forte md:font-medium"
                                    : "text-texto-suave hover:bg-superficie-forte/50 hover:text-texto",
                                  "max-md:text-texto",
                                )}
                              >
                                <Icone aria-hidden className="size-4 shrink-0 max-md:size-4.5" strokeWidth={1.75} />
                                <span className="min-w-0 flex-1 truncate">{rotulo}</span>
                                <ChevronRight aria-hidden className="size-4 text-texto-fraco md:hidden" />
                              </button>
                            );
                          })}
                        </div>
                      </div>
                    ))}
                  </nav>
                )}
              </div>

              <div className={cn("flex min-w-0 flex-1 flex-col", naLista && "max-md:hidden")}>
                <div className="area-segura-superior flex items-center px-3 md:hidden">
                  <button
                    type="button"
                    onClick={() => trocar("indice")}
                    className="flex h-10 items-center gap-1 rounded-lg pr-3 pl-1 text-texto-fraco active:bg-superficie-forte"
                  >
                    <ChevronLeft aria-hidden className="size-4.5" />
                    Voltar
                  </button>
                </div>
                <div ref={setConteudo} key={atual.id} className="min-h-0 flex-1 overflow-y-auto overscroll-contain">
                  <div className="mx-auto w-full max-w-352 px-4 pt-3 pb-10 md:px-5 md:pt-5">
                    <Suspense fallback={<div aria-hidden className="esqueleto mx-4 h-24 rounded-2xl" />}>
                      <atual.Tela />
                    </Suspense>
                  </div>
                </div>
              </div>
            </div>
          </div>
        </>
      )}
    </dialog>
  );
}
