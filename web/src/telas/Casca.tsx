import { type QueryClient, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, Outlet, useNavigate } from "@tanstack/react-router";
import { House, LogOut, ServerCog, UserRound, UsersRound } from "lucide-react";
import type { ReactNode } from "react";
import { api, chamar, eErroApi } from "@/api/cliente";
import { chaves, consultaEu, consultaInstalacao } from "@/api/consultas";
import { FaixaConexao } from "@/componentes/FaixaConexao";
import { SeloMarca } from "@/componentes/marca/Marca";
import { SeloProtecao } from "@/componentes/SeloProtecao";
import { Botao } from "@/componentes/ui/botao";
import { ROTULO_PAPEL } from "@/lib/papeis";

/** Moldura de todas as telas: a faixa de conexão fica sempre no topo. */
export function Raiz() {
  return (
    <>
      <a href="#conteudo" className="sr-only focus:not-sr-only focus:absolute focus:top-2 focus:left-2 focus:bg-fundo focus:px-3 focus:py-2">
        Pular para o conteúdo
      </a>
      <FaixaConexao />
      <Outlet />
    </>
  );
}

type Destino = "/" | "/ajustes/usuarios" | "/ajustes/sistema" | "/conta";

function ItemMenu({ to, icone, children }: { to: Destino; icone: ReactNode; children: ReactNode }) {
  return (
    <Link
      to={to}
      activeOptions={{ exact: true }}
      className="flex shrink-0 items-center gap-2.5 rounded-xl px-3 py-2 font-medium whitespace-nowrap text-texto-suave transition-colors hover:bg-superficie-elevada hover:text-texto"
      activeProps={{ className: "bg-primaria-fundo font-semibold text-primaria hover:bg-primaria-fundo hover:text-primaria", "aria-current": "page" }}
    >
      {icone}
      {children}
    </Link>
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
 * Navegação lateral (ZERIS-FRONTEND §2). Só aparecem as seções que já existem, e as de Ajustes conforme as
 * `capacidades` que o servidor devolve (a interface não deduz permissão do papel).
 * No celular a mesma barra vira um topo: marca e conta na primeira linha, selo de proteção, e o menu em linha. É um DOM só (a ordem visual muda com `order`), para não repetir a navegação.
 */
export function Casca() {
  const { data: eu } = useQuery(consultaEu);
  const { data: instalacao } = useQuery(consultaInstalacao);
  const sair = useSair();
  if (!eu) return null;
  return (
    <div className="flex min-h-dvh flex-col bg-fundo md:flex-row">
      <aside className="flex flex-wrap items-center gap-x-2 gap-y-3 border-b border-borda bg-superficie px-4 py-3 md:sticky md:top-0 md:h-dvh md:w-64 md:shrink-0 md:flex-col md:flex-nowrap md:items-stretch md:gap-6 md:border-r md:border-b-0 md:px-3 md:py-5">
        <div className="order-1 flex min-w-0 flex-1 items-center gap-3 md:flex-none md:px-2">
          <SeloMarca />
          <div className="flex min-w-0 flex-col">
            <p className="font-display text-xl leading-tight font-bold">ZERIS</p>
            {instalacao?.nome_instituicao && (
              <p className="truncate text-sm text-texto-fraco">{instalacao.nome_instituicao}</p>
            )}
          </div>
        </div>
        <nav
          aria-label="Principal"
          className="order-4 flex w-full flex-wrap gap-1 md:order-2 md:flex-col md:flex-nowrap"
        >
          <ItemMenu to="/" icone={<House aria-hidden className="size-4" />}>
            Início
          </ItemMenu>
          {eu.capacidades.administrar_plataforma && (
            <>
              <p className="mt-4 mb-1 hidden px-3 text-sm font-semibold tracking-wide text-texto-fraco uppercase md:block">
                Ajustes
              </p>
              <ItemMenu to="/ajustes/usuarios" icone={<UsersRound aria-hidden className="size-4" />}>
                Usuários
              </ItemMenu>
              <ItemMenu to="/ajustes/sistema" icone={<ServerCog aria-hidden className="size-4" />}>
                Estado do sistema
              </ItemMenu>
            </>
          )}
        </nav>
        <div className="max-md:contents md:order-3 md:mt-auto md:flex md:flex-col md:gap-3 md:border-t md:border-borda md:px-2 md:pt-4">
          <SeloProtecao className="w-full max-md:order-3 md:w-auto" />
          <p className="hidden text-sm md:block">
            <span className="font-medium">{eu.nome}</span>
            <span className="text-texto-suave"> · {ROTULO_PAPEL[eu.papel]}</span>
          </p>
          <div className="flex gap-1 max-md:order-2">
            <Link
              to="/conta"
              className="inline-flex h-8 items-center gap-2 rounded-lg px-2 text-sm font-medium text-texto-suave transition-colors hover:bg-superficie-elevada hover:text-texto"
              activeProps={{ className: "bg-primaria-fundo text-primaria hover:bg-primaria-fundo hover:text-primaria", "aria-current": "page" }}
            >
              <UserRound aria-hidden className="size-4" />
              <span className="sr-only md:not-sr-only">Minha conta</span>
            </Link>
            <Botao variante="fantasma" tamanho="pequeno" carregando={sair.isPending} onClick={() => sair.mutate()}>
              {!sair.isPending && <LogOut aria-hidden className="size-4" />}
              <span className="sr-only md:not-sr-only">Sair</span>
            </Botao>
          </div>
        </div>
      </aside>
      <main id="conteudo" className="min-w-0 flex-1 px-4 py-6 md:px-10 md:py-8">
        <Outlet />
      </main>
    </div>
  );
}
