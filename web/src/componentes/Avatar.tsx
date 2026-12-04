import type { CSSProperties } from "react";
import { iniciais, matizDoLogin } from "@/lib/preferencias";
import { cn } from "@/lib/utils";
import { SIMBOLOS } from "@/componentes/simbolos";

/** Avatar redondo: iniciais (ou o símbolo escolhido) sobre a cor do perfil. Decorativo: o nome vem ao lado. */
export function Avatar({
  nome,
  login,
  matiz,
  simbolo,
  className,
}: {
  nome: string;
  login: string;
  matiz: number | null;
  simbolo: string | null;
  className?: string;
}) {
  const Icone = simbolo ? SIMBOLOS.find((s) => s.id === simbolo)?.Icone : undefined;
  return (
    <span
      aria-hidden
      className={cn("avatar grid size-9 shrink-0 place-items-center rounded-full text-sm font-semibold select-none", className)}
      style={{ "--avatar-matiz": matiz ?? matizDoLogin(login) } as CSSProperties}
    >
      {Icone ? <Icone className="size-1/2" /> : iniciais(nome)}
    </span>
  );
}
