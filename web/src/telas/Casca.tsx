import { type QueryClient, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, Outlet, useNavigate } from "@tanstack/react-router";
import { House, LogOut, ServerCog, UserRound, UsersRound } from "lucide-react";
import type { ReactNode } from "react";
import { api, chamar, eErroApi } from "@/api/cliente";
import { chaves, consultaEu } from "@/api/consultas";
import { FaixaConexao } from "@/componentes/FaixaConexao";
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
      className="flex items-center gap-2 rounded-md px-3 py-2 text-texto hover:bg-superficie-forte"
      activeProps={{ className: "bg-superficie-forte font-semibold", "aria-current": "page" }}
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
 */
export function Casca() {
  const { data: eu } = useQuery(consultaEu);
  const sair = useSair();
  if (!eu) return null;
  return (
    <div className="flex min-h-dvh flex-col md:flex-row">
      <aside className="flex flex-col gap-4 border-b border-borda bg-superficie px-3 py-4 md:w-60 md:shrink-0 md:border-r md:border-b-0">
        <p className="px-3 text-lg font-semibold tracking-wide">ZERIS</p>
        <nav aria-label="Principal" className="flex flex-col gap-1">
          <ItemMenu to="/" icone={<House aria-hidden className="size-4" />}>
            Início
          </ItemMenu>
          {eu.capacidades.administrar_plataforma && (
            <>
              <p className="mt-3 px-3 text-sm font-medium text-texto-suave">Ajustes</p>
              <ItemMenu to="/ajustes/usuarios" icone={<UsersRound aria-hidden className="size-4" />}>
                Usuários
              </ItemMenu>
              <ItemMenu to="/ajustes/sistema" icone={<ServerCog aria-hidden className="size-4" />}>
                Estado do sistema
              </ItemMenu>
            </>
          )}
        </nav>
        <div className="mt-auto flex flex-col gap-2 border-t border-borda px-3 pt-4">
          <SeloProtecao />
          <p className="text-sm">
            <span className="font-medium">{eu.nome}</span>
            <span className="text-texto-suave"> · {ROTULO_PAPEL[eu.papel]}</span>
          </p>
          <div className="flex flex-wrap gap-1">
            <Link
              to="/conta"
              className="inline-flex h-8 items-center gap-2 rounded-md px-2 text-sm text-texto hover:bg-superficie-forte"
              activeProps={{ className: "bg-superficie-forte font-semibold", "aria-current": "page" }}
            >
              <UserRound aria-hidden className="size-4" />
              Minha conta
            </Link>
            <Botao variante="fantasma" tamanho="pequeno" carregando={sair.isPending} onClick={() => sair.mutate()}>
              {!sair.isPending && <LogOut aria-hidden className="size-4" />}
              Sair
            </Botao>
          </div>
        </div>
      </aside>
      <main id="conteudo" className="min-w-0 flex-1 px-4 py-6 md:px-8">
        <Outlet />
      </main>
    </div>
  );
}
