import type { QueryClient } from "@tanstack/react-query";
import { createRootRouteWithContext, createRoute, type ParsedLocation, redirect } from "@tanstack/react-router";
import { z } from "zod";
import { consultaEu, consultaInstalacao } from "@/api/consultas";
import { Casca, Raiz } from "@/telas/Casca";
import { TelaAparencia } from "@/telas/Aparencia";
import { TelaConta } from "@/telas/Conta";
import { TelaConvite } from "@/telas/Convite";
import { TelaEntrar } from "@/telas/Entrar";
import { TelaEstadoSistema } from "@/telas/EstadoSistema";
import { NaoEncontrada } from "@/telas/Estados";
import { TelaInicio } from "@/telas/Inicio";
import { TelaInstalacao } from "@/telas/Instalacao";
import { TelaTrocarSenha } from "@/telas/TrocarSenha";
import { TelaUsuarios } from "@/telas/Usuarios";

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

const rotaApp = createRoute({
  getParentRoute: () => raiz,
  id: "app",
  beforeLoad: async ({ context, location }) => {
    const eu = await exigirSessao(context.queryClient, location);
    if (eu.trocar_senha) throw redirect({ to: "/trocar-senha" });
    return { eu };
  },
  component: Casca,
});

const rotaInicio = createRoute({ getParentRoute: () => rotaApp, path: "/", component: TelaInicio });

const rotaConta = createRoute({ getParentRoute: () => rotaApp, path: "/conta", component: TelaConta });

const rotaAparencia = createRoute({ getParentRoute: () => rotaApp, path: "/conta/aparencia", component: TelaAparencia });

const rotaUsuarios = createRoute({
  getParentRoute: () => rotaApp,
  path: "/ajustes/usuarios",
  component: TelaUsuarios,
});

const rotaEstadoSistema = createRoute({
  getParentRoute: () => rotaApp,
  path: "/ajustes/sistema",
  component: TelaEstadoSistema,
});

export const arvore = raiz.addChildren([
  rotaEntrar,
  rotaInstalacao,
  rotaConvite,
  rotaTrocarSenha,
  rotaApp.addChildren([rotaInicio, rotaConta, rotaAparencia, rotaUsuarios, rotaEstadoSistema]),
]);
