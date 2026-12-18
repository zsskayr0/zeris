// Janela da pessoa sobre a lista (véu escuro e desfocado): a ficha completa, a mesma da rota /pessoas/$id, sem sair da
// tela de onde se veio. A pessoa (?p=) e a aba (?ficha=) ficam na URL; Esc fecha, a não ser que haja um diálogo da
// ficha aberto (aí o Esc é só dele). No celular, ocupa a tela toda.
import { useQuery } from "@tanstack/react-query";
import { UserRound, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { consultaPessoa } from "@/api/pessoas";
import { useTravaRolagem } from "@/lib/trava-rolagem";
import { type Aba, FichaDaPessoa } from "@/telas/PessoaPerfil";
import { useCelular } from "@/telas/ocorrencias/Celular";

/** Tempo da animação de saída (`.dialogo.janela[data-saindo]`). */
const SAIDA_MS = 180;

type Props = {
  id: string;
  aba: Aba | undefined;
  aoMudarAba: (a: Aba | undefined) => void;
  /** Cadastro mesclado: troca a pessoa da janela pela sobrevivente. */
  aoTrocarPessoa: (id: string) => void;
  aoFechar: () => void;
};

export function PainelPessoa({ id, aba, aoMudarAba, aoTrocarPessoa, aoFechar }: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  const [saindo, setSaindo] = useState(false);
  const espera = useRef<ReturnType<typeof setTimeout>>(undefined);
  const celular = useCelular();
  const { data: p } = useQuery(consultaPessoa(id));
  useTravaRolagem(true);

  useEffect(() => {
    // Ao fechar, o foco volta para a linha de onde se veio.
    const antes = document.activeElement as HTMLElement | null;
    if (!ref.current?.open) ref.current?.showModal();
    // O foco vai para a janela em si (Esc funciona e nenhum botão nasce com o anel de foco).
    ref.current?.focus();
    return () => {
      clearTimeout(espera.current);
      if (!document.activeElement || document.activeElement === document.body || ref.current?.contains(document.activeElement)) antes?.focus();
    };
  }, []);

  function fechar() {
    if (saindo) return;
    setSaindo(true);
    espera.current = setTimeout(aoFechar, SAIDA_MS);
  }

  return (
    <dialog
      ref={ref}
      tabIndex={-1}
      aria-label="Ficha da pessoa"
      data-saindo={saindo || undefined}
      // O `close` dos diálogos da ficha sobe pela árvore do React: só vale o desta janela.
      onClose={(e) => {
        if (e.target === e.currentTarget) aoFechar();
      }}
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        // Esc dentro de um diálogo ou menu da ficha é só deles.
        const alvo = e.target as HTMLElement;
        if (e.defaultPrevented || alvo.closest("dialog") !== e.currentTarget || e.currentTarget.querySelector("dialog[open]") || alvo.closest("[role=menu], [role=listbox]")) return;
        e.preventDefault();
        fechar();
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) fechar();
      }}
      style={celular ? { width: "100vw", height: "100dvh", maxWidth: "none", maxHeight: "none" } : { width: "min(94rem, calc(100vw - 3rem))", maxWidth: "none", maxHeight: "calc(100dvh - clamp(2rem, 10dvh, 8rem))" }}
      className={`dialogo janela m-auto overflow-hidden border border-texto/10 bg-superficie p-0 text-texto shadow-elevada outline-none ${celular ? "rounded-none" : "rounded-2xl"}`}
    >
      {/* A altura toda da tela, com folga em cima e embaixo (menor em tela baixa); no celular, a tela inteira. */}
      <div style={{ height: celular ? "100dvh" : "calc(100dvh - clamp(2rem, 10dvh, 8rem))" }} className="flex flex-col">
        <div className="flex h-10 shrink-0 items-center gap-2 border-b border-texto/10 bg-superficie-elevada pr-1.5 pl-3.5">
          <UserRound aria-hidden className="size-3.5 shrink-0 text-texto-fraco" />
          <span className="min-w-0 flex-1 truncate text-xs font-medium text-texto-suave">{p?.nome ?? "Pessoa"}</span>
          <button type="button" aria-label="Fechar" onClick={fechar} className="grid size-7 shrink-0 place-items-center rounded-md text-texto-fraco transition-colors hover:bg-texto/8 hover:text-texto">
            <X aria-hidden className="size-4" />
          </button>
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain p-4 md:p-10">
          <FichaDaPessoa id={id} aba={aba ?? "geral"} aoMudarAba={(a) => aoMudarAba(a === "geral" ? undefined : a)} aoSobrevivente={aoTrocarPessoa} />
        </div>
      </div>
    </dialog>
  );
}
