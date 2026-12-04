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

/** Selo "protegido às HH:MM" (ZERIS-ARCHITECTURE §5.1; ADR 0012). */
export function SeloProtecao({ className }: { className?: string }) {
  const { data } = useQuery(consultaProtecao);
  if (!data) return null;
  const { texto, tom, Icone } = descreverProtecao(data);
  return (
    <p className={cn("flex items-center gap-2 text-sm", className)}>
      <Icone aria-hidden className={cn("size-4 shrink-0", cores[tom])} />
      <span className={cores[tom]}>{texto}</span>
    </p>
  );
}
