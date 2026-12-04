import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ChevronRight, CircleCheck, ShieldAlert } from "lucide-react";
import { consultaEu, consultaProtecao } from "@/api/consultas";

/** Início = lista de trabalho, não dashboard (ZERIS-FRONTEND §2). Cada item leva à ação. */
export function TelaInicio() {
  const { data: eu } = useQuery(consultaEu);
  const { data: protecao } = useQuery(consultaProtecao);
  if (!eu) return null;

  const pendencias: Array<{ chave: string; titulo: string; detalhe: string }> = [];
  if (eu.capacidades.administrar_plataforma && protecao && protecao.situacao !== "em_dia") {
    pendencias.push(
      protecao.situacao === "sem_backup"
        ? {
            chave: "backup",
            titulo: "Backup externo ainda não configurado",
            detalhe: "Sem backup comprovado, o sistema não recebe dados reais.",
          }
        : { chave: "backup", titulo: "Backup atrasado", detalhe: "O último backup externo passou do intervalo esperado." },
    );
  }

  return (
    <div className="flex max-w-3xl flex-col gap-6">
      <div className="flex flex-col gap-1">
        <h1 className="font-display text-3xl font-bold tracking-tight">Início</h1>
        <p className="text-texto-suave">Olá, {eu.nome.split(" ")[0]}.</p>
      </div>
      <section aria-labelledby="pendencias" className="flex flex-col gap-2">
        <h2 id="pendencias" className="text-lg font-semibold">
          Pendências
        </h2>
        {pendencias.length === 0 ? (
          <p className="flex items-center gap-2 text-texto-suave">
            <CircleCheck aria-hidden className="size-4 text-sucesso" />
            Nenhuma pendência.
          </p>
        ) : (
          <ul className="divide-y divide-borda overflow-hidden rounded-2xl border border-borda bg-superficie">
            {pendencias.map((p) => (
              <li key={p.chave}>
                <Link
                  to="/ajustes/sistema"
                  className="flex items-center gap-3 px-5 py-4 transition-colors hover:bg-superficie-elevada"
                >
                  <ShieldAlert aria-hidden className="size-4 shrink-0 text-aviso" />
                  <span className="flex flex-1 flex-col">
                    <span className="font-medium">{p.titulo}</span>
                    <span className="text-sm text-texto-suave">{p.detalhe}</span>
                  </span>
                  <ChevronRight aria-hidden className="size-4 text-texto-suave" />
                </Link>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
