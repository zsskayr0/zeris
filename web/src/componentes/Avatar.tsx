import { type CSSProperties, useState } from "react";
import { iniciais, matizDoLogin } from "@/lib/preferencias";
import { cn } from "@/lib/utils";
import { SIMBOLOS } from "@/componentes/simbolos";

/**
 * Avatar redondo: a foto de perfil, se houver; senão, iniciais (ou o símbolo escolhido) sobre a cor do perfil.
 * Decorativo: o nome vem ao lado. Se a foto não carregar, voltam as iniciais.
 */
export function Avatar({
  nome,
  login,
  matiz,
  simbolo,
  foto,
  className,
}: {
  nome: string;
  login: string;
  matiz: number | null;
  simbolo: string | null;
  /** Endereço da foto (`urlFoto`) ou `null` para as iniciais. */
  foto?: string | null;
  className?: string;
}) {
  const [falhou, setFalhou] = useState<string | null>(null);
  const Icone = simbolo ? SIMBOLOS.find((s) => s.id === simbolo)?.Icone : undefined;
  const comFoto = !!foto && falhou !== foto;
  return (
    <span
      aria-hidden
      className={cn(
        "avatar grid size-9 shrink-0 place-items-center overflow-hidden rounded-full text-sm font-semibold select-none",
        className,
      )}
      style={{ "--avatar-matiz": matiz ?? matizDoLogin(login) } as CSSProperties}
    >
      {comFoto ? (
        <img src={foto} alt="" draggable={false} onError={() => setFalhou(foto)} className="size-full object-cover" />
      ) : Icone ? (
        <Icone className="size-1/2" />
      ) : (
        iniciais(nome)
      )}
    </span>
  );
}
