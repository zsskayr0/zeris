import type { ReactNode } from "react";
import { ArteEntrada } from "@/componentes/marca/ArteEntrada";
import { SeloMarca } from "@/componentes/marca/Marca";

/**
 * Moldura das telas antes do Início (entrada, configuração inicial, convite, troca de senha): arte à esquerda em
 * telas largas e uma coluna única com o formulário. No celular, só a coluna.
 */
export function PalcoEntrada({
  instituicao,
  children,
}: {
  instituicao?: string | null | undefined;
  children: ReactNode;
}) {
  return (
    <div className="min-h-dvh bg-fundo lg:flex lg:h-dvh lg:overflow-hidden">
      <ArteEntrada instituicao={instituicao} />
      <main id="conteudo" className="flex min-h-dvh flex-col overflow-y-auto px-6 py-10 lg:min-h-0 lg:w-xl lg:shrink-0 lg:px-14">
        <div className="mx-auto my-auto flex w-full max-w-sm flex-col gap-7">
          <div className="flex flex-col items-center gap-2 text-center">
            <SeloMarca className="size-14 rounded-2xl" />
            <p className="font-display text-3xl text-texto">ZERIS</p>
            {instituicao && <p className="text-texto-suave">{instituicao}</p>}
          </div>
          {children}
        </div>
      </main>
    </div>
  );
}
