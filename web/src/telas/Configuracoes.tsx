import { useQuery } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { ChevronLeft, ChevronRight, type LucideIcon, Palette, ServerCog, UserRound, UsersRound, X } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { consultaEu } from "@/api/consultas";
import { cn } from "@/lib/utils";
import { TelaAparencia } from "@/telas/Aparencia";
import { TelaConta } from "@/telas/Conta";
import { TelaEstadoSistema } from "@/telas/EstadoSistema";
import { TelaUsuarios } from "@/telas/Usuarios";

export const SECOES = ["conta", "aparencia", "usuarios", "sistema"] as const;
export type Secao = (typeof SECOES)[number];

type Item = { id: Secao; rotulo: string; Icone: LucideIcon; Tela: () => ReactNode };
type Grupo = { titulo: string; itens: Item[] };

/** Grupos como no ECOS: primeiro quem eu sou, depois a instituição (só para quem administra). */
function montarGrupos(administra: boolean): Grupo[] {
  return [
    {
      titulo: "Conta",
      itens: [
        { id: "conta", rotulo: "Minha conta", Icone: UserRound, Tela: TelaConta },
        { id: "aparencia", rotulo: "Aparência", Icone: Palette, Tela: TelaAparencia },
      ],
    },
    ...(administra
      ? [
          {
            titulo: "Instituição",
            itens: [
              { id: "usuarios", rotulo: "Usuários", Icone: UsersRound, Tela: TelaUsuarios },
              { id: "sistema", rotulo: "Sistema", Icone: ServerCog, Tela: TelaEstadoSistema },
            ] satisfies Item[],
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
    abrir: (secao: Secao) =>
      void navigate({ to: ".", search: (s: Record<string, unknown>) => ({ ...s, config: secao }) } as never),
    /** Trocar de seção e fechar substituem a entrada, para o "voltar" não passear pelas seções. */
    trocar: (secao: Secao) =>
      void navigate({ to: ".", search: (s: Record<string, unknown>) => ({ ...s, config: secao }), replace: true } as never),
    fechar: () =>
      void navigate({ to: ".", search: ({ config: _, ...s }: Record<string, unknown>) => s, replace: true } as never),
  };
}

/**
 * Configurações (D26): janela flutuante sobre a tela atual, com o fundo desfocado. Seções numa barra lateral
 * (no celular, a janela ocupa a tela e a lista de seções vira o índice). Usa o `<dialog>` modal: foco preso,
 * Esc fecha e o foco volta para quem abriu; nada da moldura nativa aparece.
 */
export function JanelaConfiguracoes() {
  const busca = useSearch({ strict: false }) as { config?: string };
  const { data: eu } = useQuery(consultaEu);
  const { trocar, fechar } = useConfiguracoes();
  const grupos = montarGrupos(eu?.capacidades.administrar_plataforma === true);
  const itens = grupos.flatMap((g) => g.itens);
  // Link direto para uma seção fora do menu desta pessoa: a seção abre e mostra a recusa do servidor (a interface
  // não deduz permissão). Nome desconhecido: abre em Minha conta.
  const pedida = montarGrupos(true)
    .flatMap((g) => g.itens)
    .find((i) => i.id === busca.config);
  const atual = pedida ?? (busca.config !== undefined ? itens[0] : undefined);
  const aberto = atual !== undefined && !!eu;
  const ref = useRef<HTMLDialogElement>(null);
  const [indice, setIndice] = useState(false);

  useEffect(() => {
    const d = ref.current;
    if (!d) return;
    if (aberto && !d.open) d.showModal();
    if (!aberto && d.open) d.close();
    if (!aberto) setIndice(false);
  }, [aberto]);

  return (
    <dialog
      ref={ref}
      aria-label="Configurações"
      // O React propaga o "close" dos diálogos de dentro (convidar, gerenciar) até aqui: só o desta janela fecha.
      onClose={(e) => e.target === e.currentTarget && aberto && fechar()}
      onClick={(e) => e.target === e.currentTarget && fechar()}
      className="dialogo janela-config vidro-fundo overflow-hidden p-0 text-texto shadow-elevada ring-1 ring-texto/10"
    >
      {aberto && atual && (
        <div className="flex h-full min-h-0">
          <nav
            aria-label="Seções das configurações"
            className={cn(
              "flex w-full shrink-0 flex-col gap-5 overflow-y-auto px-3 py-5 md:w-60 md:bg-texto/3",
              !indice && "max-md:hidden",
            )}
          >
            <div className="flex items-center justify-between px-2">
              <h2 className="text-xl font-bold tracking-tight">Configurações</h2>
              <BotaoFechar aoFechar={fechar} />
            </div>
            {grupos.map((g) => (
              <div key={g.titulo} className="flex flex-col gap-0.5">
                <p className="px-3 pb-1 text-sm font-semibold text-texto-fraco">{g.titulo}</p>
                {g.itens.map(({ id, rotulo, Icone }) => (
                  <button
                    key={id}
                    type="button"
                    aria-current={id === atual.id ? "page" : undefined}
                    onClick={() => {
                      trocar(id);
                      setIndice(false);
                    }}
                    className={cn(
                      "flex items-center gap-3 rounded-xl px-3 py-2.5 text-left font-medium transition-colors",
                      "max-md:bg-texto/4 max-md:py-3.5",
                      id === atual.id ? "md:bg-primaria-fundo md:text-primaria" : "text-texto-suave hover:bg-texto/6 hover:text-texto",
                      "max-md:text-texto",
                    )}
                  >
                    <Icone aria-hidden className="size-5 shrink-0" strokeWidth={1.75} />
                    <span className="flex-1">{rotulo}</span>
                    <ChevronRight aria-hidden className="size-4 text-texto-fraco md:hidden" />
                  </button>
                ))}
              </div>
            ))}
          </nav>
          <div className={cn("relative flex min-w-0 flex-1 flex-col", indice && "max-md:hidden")}>
            <div className="flex items-center justify-between gap-2 px-4 pt-4 md:hidden">
              <button
                type="button"
                onClick={() => setIndice(true)}
                className="-ml-1 flex items-center gap-1 rounded-xl py-1.5 pr-3 pl-1 font-medium text-primaria md:hidden"
              >
                <ChevronLeft aria-hidden className="size-5" />
                <span className="sr-only">Voltar para </span>
                Configurações
              </button>
              <BotaoFechar aoFechar={fechar} />
            </div>
            <div key={atual.id} className="anima-rota min-h-0 flex-1 overflow-y-auto overscroll-contain px-4 pt-2 pb-10 md:px-8 md:pt-7">
              <atual.Tela />
            </div>
          </div>
        </div>
      )}
    </dialog>
  );
}

function BotaoFechar({ aoFechar, className }: { aoFechar: () => void; className?: string }) {
  return (
    <button
      type="button"
      onClick={aoFechar}
      aria-label="Fechar configurações"
      className={cn(
        "grid size-8 shrink-0 place-items-center rounded-full bg-texto/8 text-texto-suave transition-colors hover:bg-texto/14 hover:text-texto",
        className,
      )}
    >
      <X aria-hidden className="size-4" />
    </button>
  );
}
