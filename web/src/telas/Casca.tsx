import { type QueryClient, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, Outlet, useNavigate, useRouterState } from "@tanstack/react-router";
import { Calculator, CalendarDays, CalendarX2, ChevronDown, Clock3, FileText, FileUp, HandCoins, House, LogOut, UsersRound, PanelLeftClose, PanelLeftOpen, Settings, UserRound } from "lucide-react";
import type { ReactNode } from "react";
import { api, chamar, eErroApi } from "@/api/cliente";
import { chaves, consultaEu, consultaInstalacao } from "@/api/consultas";
import { consultaTotalAClassificar } from "@/api/documentos";
import { Avatar } from "@/componentes/Avatar";
import { FaixaConexao } from "@/componentes/FaixaConexao";
import { SeloMarca } from "@/componentes/marca/Marca";
import { SeloProtecao } from "@/componentes/SeloProtecao";
import { Dica } from "@/componentes/ui/dica";
import { ItemMenu, Menu, SeparadorMenu } from "@/componentes/ui/menu";
import { ROTULO_PAPEL } from "@/lib/papeis";
import { useAcompanharAparelho, usePreferencias, useSincronizarPreferencias } from "@/lib/usePreferencias";
import { urlFoto } from "@/lib/foto";
import { cn } from "@/lib/utils";
import { JanelaConfiguracoes, useConfiguracoes } from "@/telas/Configuracoes";

/** Moldura de todas as telas: a faixa de conexão fica sempre no topo. */
export function Raiz() {
  const { preferencias } = usePreferencias();
  useAcompanharAparelho(preferencias);
  useSincronizarPreferencias();
  return (
    <>
      <a href="#conteudo" className="sr-only focus:not-sr-only focus:absolute focus:top-2 focus:left-2 focus:z-50 focus:rounded-lg focus:bg-fundo focus:px-3 focus:py-2">
        Pular para o conteúdo
      </a>
      <FaixaConexao />
      <Outlet />
    </>
  );
}

type Destino = "/" | "/agora" | "/escala" | "/pessoas" | "/ocorrencias" | "/extras" | "/beneficios" | "/documentos" | "/capturar";

/**
 * Item de navegação. No computador: linha com ícone e nome (recolhido, só o ícone, com o nome num balão).
 * No celular: botão da barra inferior, ícone sobre o nome.
 */
/** Ícone de Documentos com o contador de "A classificar" (só aparece quando há pendentes). */
function IconeDocumentos({ recolhido }: { recolhido: boolean }) {
  const { data: n = 0 } = useQuery(consultaTotalAClassificar);
  return (
    <span className="relative size-full">
      <FileText aria-hidden className="size-full" strokeWidth={1.75} />
      {n > 0 && (
        <span
          className={cn(
            "absolute -top-1.5 -right-2 grid h-4 min-w-4 place-items-center rounded-full bg-primaria px-1 text-xs leading-none font-semibold text-sobre-primaria",
            recolhido && "md:-right-2.5",
          )}
        >
          {n > 99 ? "99+" : n}
          <span className="sr-only"> a classificar,</span>
        </span>
      )}
    </span>
  );
}

function ItemNav({ to, icone, recolhido, curto, children }: { to: Destino; icone: ReactNode; recolhido: boolean; curto?: string; children: string }) {
  return (
    <Dica texto={children} desligada={!recolhido}>
      <Link
        to={to}
        activeOptions={{ exact: to === "/" }}
        className={cn(
          "group flex min-w-0 flex-1 flex-col items-center gap-0.5 rounded-xl px-0.5 py-1.5 text-xs font-medium text-texto-suave transition-colors duration-200 hover:text-texto",
          "md:flex-none md:flex-row md:gap-3 md:px-3 md:py-2 md:text-base md:hover:bg-texto/6",
          "atual:text-primaria atual:hover:text-primaria md:atual:bg-primaria-fundo md:atual:hover:bg-primaria-fundo",
        )}
        activeProps={{ "aria-current": "page" }}
      >
        <span className="grid size-6 shrink-0 place-items-center md:size-5">{icone}</span>
        <span className={cn("max-w-full truncate", recolhido && "md:sr-only")}>
          {curto ? (
            <>
              <span className="md:hidden">{curto}</span>
              <span className="max-md:hidden">{children}</span>
            </>
          ) : (
            children
          )}
        </span>
      </Link>
    </Dica>
  );
}

export function useSair() {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  return useMutation({
    mutationFn: async () => {
      try {
        await chamar(api.DELETE("/api/v1/sessao"));
      } catch (e) {
        if (!eErroApi(e, 401)) throw e; // sessão já encerrada conta como saída
      }
    },
    onSuccess: () => aoSair(queryClient, navigate),
  });
}

/** Depois de sair (ou de encerrar o aparelho atual): esquece tudo e volta ao login. */
export async function aoSair(queryClient: QueryClient, navigate: ReturnType<typeof useNavigate>) {
  queryClient.clear();
  queryClient.setQueryData(chaves.eu, null);
  await navigate({ to: "/entrar" });
}

/**
 * Casca (D26): barra lateral em vidro que recolhe para só ícones (estado salvo no perfil) e, no celular, vira a
 * barra inferior; topo com o selo de proteção e o avatar, que abre o menu do perfil. Um DOM só para a navegação.
 */
export function Casca() {
  const { data: eu } = useQuery(consultaEu);
  const { data: instalacao } = useQuery(consultaInstalacao);
  const { preferencias, mudar } = usePreferencias();
  const config = useConfiguracoes();
  const caminho = useRouterState({ select: (s) => s.location.pathname });
  const sair = useSair();
  if (!eu) return null;
  const recolhido = preferencias.menu_recolhido;
  const IconeRecolher = recolhido ? PanelLeftOpen : PanelLeftClose;
  const icone = (I: typeof House) => <I aria-hidden className="size-full" strokeWidth={1.75} />;

  return (
    <div className="min-h-dvh bg-fundo md:flex">
      <aside
        className={cn(
          "max-md:contents md:vidro md:sticky md:top-0 md:flex md:h-dvh md:shrink-0 md:flex-col md:gap-6 md:px-3 md:py-5 md:transition-all md:duration-300 md:ease-mola",
          recolhido ? "md:w-18" : "md:w-64",
        )}
      >
        <div className={cn("flex items-center gap-3 px-1.5 max-md:hidden", recolhido && "justify-center px-0")}>
          <SeloMarca />
          <div className={cn("flex min-w-0 flex-col", recolhido && "sr-only")}>
            <p className="font-display text-xl leading-tight font-bold">ZERIS</p>
            {instalacao?.nome_instituicao && <p className="truncate text-sm text-texto-fraco">{instalacao.nome_instituicao}</p>}
          </div>
        </div>
        <nav
          aria-label="Principal"
          // No celular, barra inferior em vidro.
          className="max-md:vidro max-md:area-segura-inferior max-md:fixed max-md:inset-x-0 max-md:bottom-0 max-md:z-30 max-md:flex max-md:px-2 max-md:pt-1.5 md:flex md:flex-col md:gap-1"
        >
          <ItemNav to="/" icone={icone(House)} recolhido={recolhido}>
            Início
          </ItemNav>
          <ItemNav to="/agora" icone={icone(Clock3)} recolhido={recolhido}>
            Agora
          </ItemNav>
          <ItemNav to="/escala" icone={icone(CalendarDays)} recolhido={recolhido}>
            Escala
          </ItemNav>
          <ItemNav to="/pessoas" icone={icone(UsersRound)} recolhido={recolhido}>
            Pessoas
          </ItemNav>
          <ItemNav to="/ocorrencias" icone={icone(CalendarX2)} recolhido={recolhido}>
            Ocorrências
          </ItemNav>
          {eu.capacidades.editar_dados && (
            <ItemNav to="/extras" icone={icone(HandCoins)} recolhido={recolhido} curto="Extras">
              Extras e avulsos
            </ItemNav>
          )}
          {eu.capacidades.editar_dados && (
            <ItemNav to="/beneficios" icone={icone(Calculator)} recolhido={recolhido} curto="Benefícios">
              Benefícios do mês
            </ItemNav>
          )}
          {eu.capacidades.editar_dados ? (
            <ItemNav to="/documentos" icone={<IconeDocumentos recolhido={recolhido} />} recolhido={recolhido}>
              Documentos
            </ItemNav>
          ) : (
            <ItemNav to="/capturar" icone={icone(FileUp)} recolhido={recolhido}>
              Enviar documento
            </ItemNav>
          )}
        </nav>
        <div className={cn("mt-auto flex max-md:hidden", recolhido ? "justify-center" : "px-1")}>
          <Dica texto={recolhido ? "Expandir menu" : "Recolher menu"}>
            <button
              type="button"
              onClick={() => mudar({ menu_recolhido: !recolhido })}
              aria-label={recolhido ? "Expandir menu" : "Recolher menu"}
              aria-pressed={recolhido}
              className="grid size-9 place-items-center rounded-xl text-texto-fraco transition-colors hover:bg-texto/6 hover:text-texto"
            >
              <IconeRecolher aria-hidden className="size-5" strokeWidth={1.75} />
            </button>
          </Dica>
        </div>
      </aside>

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="vidro-fundo sticky top-0 z-20 flex h-14 items-center gap-3 px-4 md:h-16 md:px-8">
          <div className="flex items-center gap-2.5 md:hidden">
            <SeloMarca className="size-8 rounded-lg" />
            <p className="font-display text-lg font-bold">ZERIS</p>
          </div>
          <div className="ml-auto flex items-center gap-2">
            <SeloProtecao compacto />
            <Menu
              rotulo="Perfil"
              botao={
                <button
                  type="button"
                  aria-label={`Perfil de ${eu.nome}`}
                  className="group flex h-9 items-center gap-1 rounded-lg px-1 transition-colors hover:bg-texto/8"
                >
                  <Avatar nome={eu.nome} login={eu.login} matiz={preferencias.avatar_matiz} simbolo={preferencias.avatar_simbolo} foto={urlFoto(eu.id, eu.foto)} className="size-7.5 text-xs" />
                  <ChevronDown aria-hidden className="size-3.5 text-texto-fraco transition-transform duration-200 group-aria-expanded:rotate-180" />
                </button>
              }
            >
              <div className="flex items-center gap-3 px-3 py-2.5">
                <Avatar nome={eu.nome} login={eu.login} matiz={preferencias.avatar_matiz} simbolo={preferencias.avatar_simbolo} foto={urlFoto(eu.id, eu.foto)} className="size-8 text-xs" />
                <div className="flex min-w-0 flex-col">
                  <p className="truncate font-semibold">{eu.nome}</p>
                  <p className="truncate text-xs text-texto-fraco">{ROTULO_PAPEL[eu.papel]}</p>
                </div>
              </div>
              <SeparadorMenu />
              <ItemMenu icone={<UserRound aria-hidden className="size-4" strokeWidth={1.8} />} aoEscolher={() => config.abrir("perfil")}>
                Perfil
              </ItemMenu>
              <ItemMenu
                icone={<Settings aria-hidden className="size-4" strokeWidth={1.8} />}
                // No celular, a lista de seções vem primeiro; no computador, a Aparência já aparece ao lado.
                aoEscolher={() => config.abrir(globalThis.matchMedia?.("(max-width: 47.99rem)").matches ? "indice" : "aparencia")}
              >
                Configurações
              </ItemMenu>
              <SeparadorMenu />
              <ItemMenu perigo icone={<LogOut aria-hidden className="size-4" strokeWidth={1.8} />} aoEscolher={() => sair.mutate()}>
                Sair
              </ItemMenu>
            </Menu>
          </div>
        </header>
        <main id="conteudo" className="min-w-0 flex-1 px-4 pt-4 pb-28 md:px-10 md:pt-6 md:pb-10">
          <div key={caminho} className={cn("anima-rota mx-auto w-full", caminho.startsWith("/pessoas") || caminho.startsWith("/ocorrencias") || caminho.startsWith("/beneficios") ? "max-w-7xl" : "max-w-5xl")}>
            <Outlet />
          </div>
        </main>
        <JanelaConfiguracoes />
      </div>
    </div>
  );
}
