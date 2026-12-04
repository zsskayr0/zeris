import { useQuery } from "@tanstack/react-query";
import { ShieldAlert, ShieldCheck, ShieldX } from "lucide-react";
import type { Protecao } from "@/api/cliente";
import { consultaProtecao } from "@/api/consultas";
import { formatarQuando } from "@/lib/formato";
import { cn } from "@/lib/utils";

export function descreverProtecao(p: Protecao, agora?: Date) {
  switch (p.situacao) {
    case "em_dia":
      return { texto: `Protegido às ${formatarQuando(p.protegido_ate!, agora)}`, tom: "sucesso", Icone: ShieldCheck } as const;
    case "atrasado":
      return {
        texto: `Backup atrasado · último ${formatarQuando(p.protegido_ate!, agora)}`,
        tom: "perigo",
        Icone: ShieldX,
      } as const;
    case "sem_backup":
      return { texto: "Sem backup externo", tom: "aviso", Icone: ShieldAlert } as const;
  }
}

const cores = { sucesso: "text-sucesso", perigo: "text-perigo", aviso: "text-aviso" } as const;

/**
 * Selo "protegido às HH:MM" (ZERIS-ARCHITECTURE §5.1; ADR 0012). `compacto`: pílula do topo da casca; no celular
 * fica só o ícone (a forma do escudo muda com a situação, e o texto segue para leitores de tela).
 */
export function SeloProtecao({ className, compacto }: { className?: string; compacto?: boolean }) {
  const { data } = useQuery(consultaProtecao);
  if (!data) return null;
  const { texto, tom, Icone } = descreverProtecao(data);
  return (
    <p
      className={cn(
        "flex items-center gap-2 text-sm",
        compacto && "h-9 rounded-full bg-texto/6 px-3 font-medium max-sm:px-2.5",
        className,
      )}
    >
      <Icone aria-hidden className={cn("size-4 shrink-0", cores[tom])} />
      <span className={cn(cores[tom], compacto && "max-sm:sr-only")}>{texto}</span>
    </p>
  );
}
