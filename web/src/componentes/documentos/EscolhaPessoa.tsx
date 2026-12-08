// Escolha de pessoa para documentos (F1, fatia 3): quem trabalhou hoje ou ontem aparece primeiro (escala da fatia 2),
// em botões de um toque; as demais, num seletor com busca. Escala indisponível: só o seletor, sem inventar ordem.
import { useQuery } from "@tanstack/react-query";
import { CalendarCheck } from "lucide-react";
import { useMemo } from "react";
import { consultaEscalaDia, type EscalaDia } from "@/api/escala";
import { consultaPessoas } from "@/api/pessoas";
import { Seletor } from "@/componentes/ui/seletor";
import { type DataIso, somarDias } from "@/lib/datas";
import { cn } from "@/lib/utils";

export type PessoaEscolhivel = { id: string; nome: string; escalada: boolean };

const naEscala = (e: EscalaDia | undefined) =>
  new Set([...(e?.plantoes.flatMap((p) => p.membros.map((m) => m.pessoa_id)) ?? []), ...(e?.expediente.membros.map((m) => m.pessoa_id) ?? [])]);

/** Equipe atual, com quem trabalhou hoje ou ontem primeiro (em ordem alfabética dentro de cada grupo). */
export function usePessoasEscolhiveis(dia: DataIso): { pessoas: PessoaEscolhivel[]; carregando: boolean; erro: unknown } {
  const lista = useQuery(consultaPessoas({ visao: "equipe_atual" }));
  const hoje = useQuery({ ...consultaEscalaDia(dia), placeholderData: undefined });
  const ontem = useQuery({ ...consultaEscalaDia(somarDias(dia, -1)), placeholderData: undefined });
  const pessoas = useMemo(() => {
    const escalados = new Set([...naEscala(hoje.data), ...naEscala(ontem.data)]);
    return (lista.data ?? [])
      .map((p) => ({ id: p.id, nome: p.apelido ? `${p.nome} (${p.apelido})` : p.nome, escalada: escalados.has(p.id) }))
      .sort((a, b) => Number(b.escalada) - Number(a.escalada) || a.nome.localeCompare(b.nome, "pt-BR"));
  }, [lista.data, hoje.data, ontem.data]);
  return { pessoas, carregando: lista.isPending, erro: lista.error };
}

/** Botões dos escalados (até `max`) e o seletor com todas. */
export function EscolhaPessoa({
  pessoas,
  valor,
  aoMudar,
  max = 6,
  rotulo = "Pessoa",
}: {
  pessoas: PessoaEscolhivel[];
  valor: string;
  aoMudar: (id: string) => void;
  max?: number;
  rotulo?: string;
}) {
  const rapidas = pessoas.filter((p) => p.escalada).slice(0, max);
  const opcoes = useMemo(
    () => [
      { valor: "", rotulo: "Escolha a pessoa" },
      ...pessoas.map((p) => ({ valor: p.id, rotulo: p.nome, descricao: p.escalada ? "Escalada hoje ou ontem" : undefined })),
    ],
    [pessoas],
  );
  return (
    <div className="flex flex-col gap-2">
      {rapidas.length > 0 && (
        <div role="group" aria-label="Escaladas hoje ou ontem" className="flex flex-wrap gap-2">
          {rapidas.map((p) => (
            <button
              key={p.id}
              type="button"
              aria-pressed={valor === p.id}
              onClick={() => aoMudar(p.id)}
              className={cn(
                "flex h-10 items-center gap-1.5 rounded-xl px-3 text-sm font-medium transition-all duration-200 ease-mola active:scale-97",
                valor === p.id ? "bg-primaria text-sobre-primaria" : "bg-texto/8 text-texto hover:bg-texto/12",
              )}
            >
              <CalendarCheck aria-hidden className="size-4" />
              {p.nome}
            </button>
          ))}
        </div>
      )}
      <Seletor rotulo={rotulo} opcoes={opcoes} valor={valor} aoMudar={aoMudar} busca />
    </div>
  );
}
