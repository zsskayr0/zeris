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
            detalhe: "Sem backup comprovado, nada de dados reais.",
          }
        : { chave: "backup", titulo: "Backup atrasado", detalhe: "O último backup externo passou do prazo." },
    );
  }

  return (
    <div className="flex max-w-3xl flex-col gap-6">
      <div className="flex flex-col gap-1">
        <h1 className="text-3xl font-bold tracking-tight">Início</h1>
        <p className="text-texto-suave">Olá, {eu.nome.split(" ")[0]}.</p>
      </div>
      <section aria-labelledby="pendencias" className="flex flex-col gap-2">
        <h2 id="pendencias" className="px-1 text-sm font-semibold text-texto-suave">
          Pendências
        </h2>
        {pendencias.length === 0 ? (
          <p className="anima-item flex items-center gap-3 rounded-3xl bg-superficie px-5 py-4 text-texto-suave shadow-suave">
            <CircleCheck aria-hidden className="size-5 text-sucesso" />
            Nenhuma pendência.
          </p>
        ) : (
          <ul className="flex flex-col gap-0.5 rounded-3xl bg-superficie p-2 shadow-suave">
            {pendencias.map((p) => (
              <li key={p.chave} className="anima-item">
                <Link
                  to="/"
                  search={{ config: "sistema" }}
                  className="flex items-center gap-3 rounded-2xl px-3 py-3 transition-all duration-200 ease-mola hover:bg-texto/4 active:scale-99"
                >
                  <span aria-hidden className="grid size-10 shrink-0 place-items-center rounded-full bg-aviso-fundo text-aviso">
                    <ShieldAlert className="size-5" />
                  </span>
                  <span className="flex flex-1 flex-col">
                    <span className="font-medium">{p.titulo}</span>
                    <span className="text-sm text-texto-suave">{p.detalhe}</span>
                  </span>
                  <ChevronRight aria-hidden className="size-5 text-texto-fraco" />
                </Link>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
