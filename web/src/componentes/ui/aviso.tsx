import { CircleAlert, CircleCheck, Info, TriangleAlert } from "lucide-react";
import type { ReactNode } from "react";
import { cn } from "@/lib/utils";

const tons = {
  info: { classe: "border-info/40 bg-info-fundo text-texto", icone: Info, cor: "text-info" },
  sucesso: { classe: "border-sucesso/40 bg-sucesso-fundo text-texto", icone: CircleCheck, cor: "text-sucesso" },
  aviso: { classe: "border-aviso/40 bg-aviso-fundo text-texto", icone: TriangleAlert, cor: "text-aviso" },
  perigo: { classe: "border-perigo/40 bg-perigo-fundo text-texto", icone: CircleAlert, cor: "text-perigo" },
} as const;

/** Mensagem com ícone + texto (nunca só cor). Erros usam `role="alert"`. */
export function Aviso({
  tom = "info",
  titulo,
  children,
  className,
}: {
  tom?: keyof typeof tons;
  titulo?: ReactNode;
  children?: ReactNode;
  className?: string;
}) {
  const { classe, icone: Icone, cor } = tons[tom];
  return (
    <div role={tom === "perigo" ? "alert" : "status"} className={cn("flex gap-3 rounded-xl border px-4 py-3", classe, className)}>
      <Icone aria-hidden className={cn("mt-0.5 size-4 shrink-0", cor)} />
      <div className="flex flex-col gap-1">
        {titulo && <p className="font-semibold">{titulo}</p>}
        {children}
      </div>
    </div>
  );
}
