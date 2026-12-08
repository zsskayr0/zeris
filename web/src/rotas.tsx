import type { QueryClient } from "@tanstack/react-query";
import { createRootRouteWithContext, createRoute, type ParsedLocation, redirect } from "@tanstack/react-router";
import { z } from "zod";
import { consultaEu, consultaInstalacao } from "@/api/consultas";
import { Casca, Raiz } from "@/telas/Casca";
import type { Secao } from "@/telas/Configuracoes";
import { TelaConvite } from "@/telas/Convite";
import { TelaEntrar } from "@/telas/Entrar";
import { NaoEncontrada } from "@/telas/Estados";
import { TelaInicio } from "@/telas/Inicio";
import { TelaInstalacao } from "@/telas/Instalacao";
import { TelaPessoa } from "@/telas/PessoaPerfil";
import { TelaPessoas } from "@/telas/Pessoas";
import { TelaTrocarSenha } from "@/telas/TrocarSenha";

type Contexto = { queryClient: QueryClient };

/** Só aceita caminhos internos (evita redirecionamento aberto via `?voltar=`). */
export function destinoSeguro(voltar: string | undefined): string {
  if (!voltar || !voltar.startsWith("/") || voltar.startsWith("//") || voltar.startsWith("/\\")) return "/";
  if (voltar.startsWith("/entrar")) return "/";
  return voltar;
}

async function exigirSessao(queryClient: QueryClient, location: ParsedLocation) {
  const eu = await queryClient.ensureQueryData(consultaEu);
  if (!eu) throw redirect({ to: "/entrar", search: { voltar: location.href } });
  return eu;
}

const raiz = createRootRouteWithContext<Contexto>()({
  component: Raiz,
  notFoundComponent: NaoEncontrada,
});

const rotaEntrar = createRoute({
  getParentRoute: () => raiz,
  path: "/entrar",
  validateSearch: z.object({ voltar: z.string().optional() }),
  beforeLoad: async ({ context, search }) => {
    // Sem servidor, mostra o formulário mesmo assim; a faixa de conexão explica o problema.
    const [eu, instalacao] = await Promise.all([
      context.queryClient.ensureQueryData(consultaEu).catch(() => null),
      context.queryClient.ensureQueryData(consultaInstalacao).catch(() => null),
    ]);
    if (eu) throw redirect({ href: destinoSeguro(search.voltar) });
    if (instalacao && !instalacao.configurada) throw redirect({ to: "/instalacao" });
  },
  component: TelaEntrar,
});

/** Configuração inicial: só enquanto não há nenhum usuário (D24). */
const rotaInstalacao = createRoute({
  getParentRoute: () => raiz,
  path: "/instalacao",
  beforeLoad: async ({ context }) => {
    // Busca de novo: outra aba pode ter terminado a configuração.
    const instalacao = await context.queryClient.fetchQuery({ ...consultaInstalacao, staleTime: 0 }).catch(() => null);
    if (instalacao?.configurada) throw redirect({ to: "/entrar" });
  },
  component: TelaInstalacao,
});

/** Registro por convite ou redefinição de senha (D22). Pública: quem abre ainda não tem conta. */
const rotaConvite = createRoute({
  getParentRoute: () => raiz,
  path: "/convite/$token",
  component: TelaConvite,
});

const rotaTrocarSenha = createRoute({
  getParentRoute: () => raiz,
  path: "/trocar-senha",
  beforeLoad: async ({ context, location }) => ({ eu: await exigirSessao(context.queryClient, location) }),
  component: TelaTrocarSenha,
});

/**
 * Área logada. `?config=<seção>` abre a janela de Configurações sobre a tela atual (ver telas/Configuracoes.tsx):
 * parâmetro de busca e não rota, para a tela de baixo continuar onde estava, o "voltar" fechar a janela e o link
 * levar direto à seção.
 */
const rotaApp = createRoute({
  getParentRoute: () => raiz,
  id: "app",
  validateSearch: z.object({ config: z.string().optional() }),
  beforeLoad: async ({ context, location }) => {
    const eu = await exigirSessao(context.queryClient, location);
    if (eu.trocar_senha) throw redirect({ to: "/trocar-senha" });
    return { eu };
  },
  component: Casca,
});

const rotaInicio = createRoute({ getParentRoute: () => rotaApp, path: "/", component: TelaInicio });

const data = z.string().regex(/^\d{4}-\d{2}-\d{2}$/);
const lista = <T extends z.ZodType>(t: T) => z.array(t).optional().catch(undefined);

/** Pessoas: o estado da tabela (visão, data, filtros, colunas, ordem) fica na URL, para voltar e compartilhar. */
const rotaPessoas = createRoute({
  getParentRoute: () => rotaApp,
  path: "/pessoas",
  validateSearch: z.object({
    visao: z.enum(["equipe_atual", "externos", "desligados", "todos"]).optional().catch(undefined),
    em: data.optional().catch(undefined),
    busca: z.string().optional().catch(undefined),
    vinculo: lista(z.enum(["clt", "informal", "contrato", "externo_extra"])),
    equipe: lista(z.string()),
    situacao: lista(z.enum(["ativo", "desligado", "desconhecida"])),
    colunas: lista(z.string()),
    ordem: z.string().optional().catch(undefined),
    novo: z.boolean().optional().catch(undefined),
  }),
  component: TelaPessoas,
});

const rotaPessoa = createRoute({
  getParentRoute: () => rotaApp,
  path: "/pessoas/$id",
  validateSearch: z.object({
    aba: z.enum(["geral", "pessoais", "trabalho", "vinculo", "dependentes", "beneficios", "ferias", "documentos", "historico"]).optional().catch(undefined),
    em: data.optional().catch(undefined),
  }),
  component: TelaPessoa,
});

/** Endereços antigos (antes da janela de Configurações): continuam valendo e abrem a seção certa. */
function atalhoConfig(path: string, secao: Secao) {
  return createRoute({
    getParentRoute: () => rotaApp,
    path,
    beforeLoad: () => {
      throw redirect({ to: "/", search: { config: secao }, replace: true });
    },
  });
}
const atalhos = [
  atalhoConfig("/conta", "perfil"),
  atalhoConfig("/conta/aparencia", "aparencia"),
  atalhoConfig("/ajustes/usuarios", "usuarios"),
  atalhoConfig("/ajustes/sistema", "sistema"),
  atalhoConfig("/estado", "sistema"),
];

export const arvore = raiz.addChildren([
  rotaEntrar,
  rotaInstalacao,
  rotaConvite,
  rotaTrocarSenha,
  rotaApp.addChildren([rotaInicio, rotaPessoas, rotaPessoa, ...atalhos]),
]);
