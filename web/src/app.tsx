import { MutationCache, QueryCache, QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createRouter, type RouterHistory, RouterProvider } from "@tanstack/react-router";
import { ErroDeRede, eErroApi } from "@/api/cliente";
import { chaves } from "@/api/consultas";
import { ProvedorAvisos } from "@/componentes/ui/avisos";
import { CarregandoRota, ErroDeRota } from "@/telas/Estados";
import { arvore } from "@/rotas";

export function criarApp(history?: RouterHistory) {
  let router: ReturnType<typeof criarRoteador>;

  /** A sessão caiu no meio do uso (expirou, foi revogada, senha trocada em outro aparelho). */
  function aoErro(e: unknown) {
    if (eErroApi(e, 401) && queryClient.getQueryData(chaves.eu)) {
      queryClient.clear();
      queryClient.setQueryData(chaves.eu, null);
      void router.navigate({ to: "/entrar", search: { voltar: router.state.location.href } });
    } else if (eErroApi(e, 403, "troca_de_senha_pendente")) {
      void queryClient.invalidateQueries({ queryKey: chaves.eu });
      void router.navigate({ to: "/trocar-senha" });
    }
  }

  const queryClient = new QueryClient({
    queryCache: new QueryCache({ onError: aoErro }),
    mutationCache: new MutationCache({ onError: aoErro }),
    defaultOptions: {
      queries: {
        // Só repete falha de rede; erro da API (401, 403, 422…) não melhora repetindo.
        retry: (tentativas, e) => e instanceof ErroDeRede && tentativas < 2,
        refetchOnWindowFocus: true,
      },
      mutations: { retry: false },
    },
  });

  router = criarRoteador(queryClient, history);
  adiantarTela(router);
  return { router, queryClient };
}

/**
 * Na abertura, baixa o pedaço da tela do endereço junto com a checagem da sessão, e não depois dela: numa rede lenta
 * seria uma ida e volta a mais. Sem efeito nas telas que já vêm no pacote principal.
 */
function adiantarTela(router: ReturnType<typeof criarRoteador>) {
  const [, , rota] = router.getMatchedRoutes(router.history.location.pathname);
  const tela = rota?.options.component as { preload?: () => Promise<unknown> } | undefined;
  void tela?.preload?.()?.catch(() => undefined);
}

function criarRoteador(queryClient: QueryClient, history?: RouterHistory) {
  return createRouter({
    routeTree: arvore,
    context: { queryClient },
    ...(history ? { history } : {}),
    defaultPreload: "intent",
    defaultPendingMs: 300,
    defaultPendingComponent: CarregandoRota,
    defaultErrorComponent: ErroDeRota,
    scrollRestoration: true,
  });
}

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof criarRoteador>;
  }
}

export function App({ app }: { app: ReturnType<typeof criarApp> }) {
  return (
    <QueryClientProvider client={app.queryClient}>
      <ProvedorAvisos>
        <RouterProvider router={app.router} />
      </ProvedorAvisos>
    </QueryClientProvider>
  );
}
