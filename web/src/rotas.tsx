import type { QueryClient } from "@tanstack/react-query";
import { createRootRouteWithContext, createRoute, lazyRouteComponent, type ParsedLocation, redirect } from "@tanstack/react-router";
import { z } from "zod";
import { consultaEu, consultaInstalacao } from "@/api/consultas";
import { TelaAgora } from "@/telas/Agora";
import { Casca, Raiz } from "@/telas/Casca";
import type { Secao } from "@/telas/Configuracoes";
import { TelaEntrar } from "@/telas/Entrar";
import { NaoEncontrada } from "@/telas/Estados";
import { TelaInicio } from "@/telas/Inicio";
import { TelaPessoas } from "@/telas/Pessoas";

// Cada tela vira um pedaço à parte: abrir o app não baixa nem interpreta o que não será usado.
const TelaEscala = lazyRouteComponent(() => import("@/telas/escala/Calendario"), "TelaEscala");
const TelaCapturar = lazyRouteComponent(() => import("@/telas/Capturar"), "TelaCapturar");
const TelaAClassificar = lazyRouteComponent(() => import("@/telas/documentos/AClassificar"), "TelaAClassificar");
const TelaExplorador = lazyRouteComponent(() => import("@/telas/documentos/Explorador"), "TelaExplorador");
const TelaCruzamento = lazyRouteComponent(() => import("@/telas/documentos/Cruzamento"), "TelaCruzamento");
const TelaImportacoesDocumentos = lazyRouteComponent(() => import("@/telas/documentos/Importacoes"), "TelaImportacoesDocumentos");
const TelaConvite = lazyRouteComponent(() => import("@/telas/Convite"), "TelaConvite");
const TelaInstalacao = lazyRouteComponent(() => import("@/telas/Instalacao"), "TelaInstalacao");
const TelaPessoa = lazyRouteComponent(() => import("@/telas/PessoaPerfil"), "TelaPessoa");
const TelaImportarOcorrencias = lazyRouteComponent(() => import("@/telas/importacao/Ocorrencias"), "TelaImportarOcorrencias");
const TelaLinhaDoTempo = lazyRouteComponent(() => import("@/telas/LinhaDoTempo"), "TelaLinhaDoTempo");
const TelaOcorrencias = lazyRouteComponent(() => import("@/telas/Ocorrencias"), "TelaOcorrencias");
const TelaBeneficios = lazyRouteComponent(() => import("@/telas/beneficios/TelaBeneficios"), "TelaBeneficios");
const TelaFolha = lazyRouteComponent(() => import("@/telas/folha/Folha"), "TelaFolha");
const TelaParalelo = lazyRouteComponent(() => import("@/telas/paralelo/Paralelo"), "TelaParalelo");
const TelaExtras = lazyRouteComponent(() => import("@/telas/pagamentos/Extras"), "TelaExtras");
const TelaMesclar = lazyRouteComponent(() => import("@/telas/pessoas/Mesclar"), "TelaMesclar");
const TelaTrocarSenha = lazyRouteComponent(() => import("@/telas/TrocarSenha"), "TelaTrocarSenha");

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

/** Aplicativos que já abriram nesta página (a primeira entrada é a abertura do app, não um clique no menu). */
const jaAbriram = new WeakSet<QueryClient>();

/** Celular: a mesma quebra da casca (barra inferior abaixo de 48rem). */
const ehCelular = () => globalThis.matchMedia?.("(max-width: 47.99rem)").matches === true;

const rotaInicio = createRoute({
  getParentRoute: () => rotaApp,
  path: "/",
  beforeLoad: ({ context, search }) => {
    const abertura = !jaAbriram.has(context.queryClient);
    jaAbriram.add(context.queryClient);
    // No celular, a Direção abre o app no "Agora" (F1, fatia 2). O "Início" continua a um toque na barra.
    if (abertura && !search.config && context.eu.capacidades.administrar_plataforma && ehCelular()) throw redirect({ to: "/agora", replace: true });
  },
  component: TelaInicio,
});

const data = z.string().regex(/^\d{4}-\d{2}-\d{2}$/);

/** Quem está de plantão (ZERIS-FRONTEND §5.2). Sem `dia`, o instante do aparelho; com `dia`, a escala daquele dia. */
const rotaAgora = createRoute({
  getParentRoute: () => rotaApp,
  path: "/agora",
  validateSearch: z.object({ dia: data.optional().catch(undefined) }),
  beforeLoad: ({ context }) => {
    jaAbriram.add(context.queryClient);
  },
  component: TelaAgora,
});
/** Calendário da escala (F2, fatia 2): mês e plantão aberto (equipe + dia) na URL. */
const rotaEscala = createRoute({
  getParentRoute: () => rotaApp,
  path: "/escala",
  validateSearch: z.object({
    visao: z.enum(["dia", "semana", "quinzena", "mes", "linha"]).optional().catch(undefined),
    mes: z.string().regex(/^\d{4}-\d{2}$/).optional().catch(undefined),
    dia: data.optional().catch(undefined),
    equipe: z.string().optional().catch(undefined),
  }),
  component: TelaEscala,
});
/** Captura (F1, fatia 3): o Compartilhar → ZERIS e o atalho "Atestado" do ícone chegam aqui. */
const rotaCapturar = createRoute({
  getParentRoute: () => rotaApp,
  path: "/capturar",
  validateSearch: z.object({
    compartilhado: z.string().max(40).optional().catch(undefined),
    modo: z.enum(["atestado"]).optional().catch(undefined),
  }),
  beforeLoad: ({ context }) => {
    jaAbriram.add(context.queryClient);
  },
  component: TelaCapturar,
});

/** Documentos: só quem edita dados vê o acervo e a fila; a Consulta só envia (D13), e vai para a captura. */
const soQuemClassifica = ({ context }: { context: { eu: { capacidades: { editar_dados: boolean } } } }) => {
  if (!context.eu.capacidades.editar_dados) throw redirect({ to: "/capturar", replace: true });
};
const rotaAcervo = createRoute({ getParentRoute: () => rotaApp, path: "/documentos",
  validateSearch: z.object({
    dep: z.string().max(40).optional().catch(undefined),
    eq: z.string().max(40).optional().catch(undefined),
    pessoa: z.string().max(40).optional().catch(undefined),
    doc: z.string().max(40).optional().catch(undefined),
  }),
  beforeLoad: soQuemClassifica,
  component: TelaExplorador,
});
const rotaAClassificar = createRoute({
  getParentRoute: () => rotaApp,
  path: "/documentos/a-classificar",
  beforeLoad: soQuemClassifica,
  component: TelaAClassificar,
});

const rotaImportacoesDocumentos = createRoute({
  getParentRoute: () => rotaApp,
  path: "/documentos/importacoes",
  beforeLoad: soQuemClassifica,
  component: TelaImportacoesDocumentos,
});
const rotaCruzamento = createRoute({ getParentRoute: () => rotaApp, path: "/documentos/cruzamento", beforeLoad: soQuemClassifica, component: TelaCruzamento });

/** Aba da ficha aberta na janela da pessoa (?ficha=), junto de ?p=. */
const abaDaFicha = z.enum(["geral", "pessoais", "trabalho", "vinculo", "dependentes", "beneficios", "pagamentos", "ferias", "escala", "ocorrencias", "documentos", "historico"]).optional().catch(undefined);

const lista = <T extends z.ZodType>(t: T) => z.array(t).optional().catch(undefined);

/** Pessoas: o estado da tabela (visão, data, filtros, colunas, ordem) fica na URL, para voltar e compartilhar. */
const rotaPessoas = createRoute({
  getParentRoute: () => rotaApp,
  path: "/pessoas",
  validateSearch: z.object({
    visao: z.enum(["equipe_atual", "afastados", "externos", "desligados", "todos"]).optional().catch(undefined),
    em: data.optional().catch(undefined),
    busca: z.string().optional().catch(undefined),
    vinculo: lista(z.enum(["clt", "informal", "contrato", "externo_extra"])),
    equipe: lista(z.string()),
    situacao: lista(z.enum(["ativo", "desligado", "desconhecida"])),
    colunas: lista(z.string()),
    ordem: z.string().optional().catch(undefined),
    novo: z.boolean().optional().catch(undefined),
    aba: z.enum(["quadro"]).optional().catch(undefined),
    quadro: z.enum(["organograma"]).optional().catch(undefined),
    agrupar: z.enum(["plantao"]).optional().catch(undefined),
    /** Pessoa aberta no painel ao lado da lista. */
    p: z.string().max(40).optional().catch(undefined),
    ficha: abaDaFicha,
  }),
  component: TelaPessoas,
});

/** Linha do tempo de todos: filtros na URL. */
const rotaLinhaDoTempo = createRoute({
  getParentRoute: () => rotaApp,
  path: "/linha-do-tempo",
  validateSearch: z.object({
    vista: z.enum(["lista"]).optional().catch(undefined),
    ordem: z.enum(["admissao", "departamento"]).optional().catch(undefined),
    periodo: z.enum(["30", "90", "ano"]).optional().catch(undefined),
    tipos: lista(z.string()),
    departamento: z.string().optional().catch(undefined),
    pessoa: z.string().optional().catch(undefined),
  }),
  component: TelaLinhaDoTempo,
});

/** Ocorrências (F2): competência, visão e filtros na URL, para voltar e compartilhar. */
const rotaOcorrencias = createRoute({
  getParentRoute: () => rotaApp,
  path: "/ocorrencias",
  validateSearch: z.object({
    competencia: z.string().regex(/^\d{4}-\d{2}$/).optional().catch(undefined),
    visao: z.enum(["atestados"]).optional().catch(undefined),
    tipo: lista(z.string()),
    equipe: lista(z.string()),
    origem: lista(z.string()),
    pessoa: z.string().max(40).optional().catch(undefined),
    /** Situação das pessoas na lista (Ativos por padrão, como em Pessoas). */
    quem: z.enum(["equipe_atual", "afastados", "externos", "desligados", "todos"]).optional().catch(undefined),
    /** Vista: a lista (padrão) ou o calendário do mês; `modo=pessoa` troca o calendário pela tabela por pessoa. */
    vista: z.enum(["mes"]).optional().catch(undefined),
    modo: z.enum(["pessoa"]).optional().catch(undefined),
    p: z.string().max(40).optional().catch(undefined),
    ficha: abaDaFicha,
  }),
  component: TelaOcorrencias,
});

/** Extras e avulsos (F3, fatia 1): quem vê valores (a Consulta não). A aba fica na URL. */
const rotaExtras = createRoute({
  getParentRoute: () => rotaApp,
  path: "/extras",
  validateSearch: z.object({ aba: z.enum(["pagos"]).optional().catch(undefined) }),
  beforeLoad: ({ context }) => {
    if (!context.eu.capacidades.editar_dados) throw redirect({ to: "/", replace: true });
  },
  component: TelaExtras,
});

/** Benefícios do mês (F3, fatia 2): Direção e Administrativo leem (a Consulta não); calcular e ajustar, a Direção. */
/** Folha do mês (F3; D44): a tabela para digitar no sistema da folha. */
const rotaFolha = createRoute({
  getParentRoute: () => rotaApp,
  path: "/folha",
  validateSearch: z.object({
    competencia: z.string().regex(/^\d{4}-\d{2}$/).optional().catch(undefined),
    aba: z.enum(["folha", "complemento"]).optional().catch(undefined),
  }),
  beforeLoad: ({ context }) => {
    if (!context.eu.capacidades.editar_dados) throw redirect({ to: "/", replace: true });
  },
  component: TelaFolha,
});

const rotaBeneficios = createRoute({
  getParentRoute: () => rotaApp,
  path: "/beneficios",
  validateSearch: z.object({ competencia: z.string().regex(/^\d{4}-\d{2}$/).optional().catch(undefined) }),
  beforeLoad: ({ context }) => {
    if (!context.eu.capacidades.editar_dados) throw redirect({ to: "/", replace: true });
  },
  component: TelaBeneficios,
});

/** Competência em paralelo (F4; D43): só a Direção; entra por Benefícios do mês. */
const rotaParalelo = createRoute({
  getParentRoute: () => rotaApp,
  path: "/paralelo",
  validateSearch: z.object({ competencia: z.string().regex(/^\d{4}-\d{2}$/).optional().catch(undefined) }),
  beforeLoad: ({ context }) => {
    if (!context.eu.capacidades.administrar_plataforma) throw redirect({ to: "/", replace: true });
  },
  component: TelaParalelo,
});

/** Importar ocorrências (D51): o lote fica na URL, para parar e voltar. */
const rotaImportar = createRoute({
  getParentRoute: () => rotaApp,
  path: "/ocorrencias/importar",
  validateSearch: z.object({
    lote: z.string().optional().catch(undefined),
    etapa: z.enum(["decisoes", "previa"]).optional().catch(undefined),
  }),
  component: TelaImportarOcorrencias,
});

/** Mesclar duplicados (só a Direção; a tela avisa os outros papéis). `a` fica, `b` vira lápide. */
const rotaMesclar = createRoute({
  getParentRoute: () => rotaApp,
  path: "/pessoas/mesclar",
  validateSearch: z.object({ a: z.string().max(40).optional().catch(undefined), b: z.string().max(40).optional().catch(undefined) }),
  component: TelaMesclar,
});

const rotaPessoa = createRoute({
  getParentRoute: () => rotaApp,
  path: "/pessoas/$id",
  validateSearch: z.object({
    aba: z.enum(["geral", "pessoais", "trabalho", "vinculo", "dependentes", "beneficios", "pagamentos", "ferias", "escala", "ocorrencias", "documentos", "historico"]).optional().catch(undefined),
    em: data.optional().catch(undefined),
    /** Competência aberta em Ocorrências (o link do "Como chegou"). */
    competencia: z.string().regex(/^\d{4}-\d{2}$/).optional().catch(undefined),
    /** Veio de um cadastro mesclado (o servidor redirecionou para a sobrevivente). */
    mesclada: z.boolean().optional().catch(undefined),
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
  rotaApp.addChildren([rotaInicio, rotaAgora, rotaEscala, rotaCapturar, rotaAcervo, rotaAClassificar, rotaImportacoesDocumentos, rotaCruzamento, rotaPessoas, rotaMesclar, rotaPessoa, rotaLinhaDoTempo, rotaOcorrencias, rotaImportar, rotaExtras, rotaBeneficios, rotaFolha, rotaParalelo, ...atalhos]),
]);
