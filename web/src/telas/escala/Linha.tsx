// Linha do tempo da escala: o Gantt com uma linha por pessoa, agrupada por plantão, com as faixas de escala, férias e
// afastamento ao longo dos meses. Os dados são os de `/linha-do-tempo/faixas` (a mesma fonte da tela Linha do tempo).
import { useQuery } from "@tanstack/react-query";
import { useMemo } from "react";
import { consultaFaixas } from "@/api/linhaDoTempo";
import { Gantt, type GrupoGantt } from "@/componentes/pessoas/Gantt";
import { Aviso } from "@/componentes/ui/aviso";
import { hoje, primeiroDoMes, somarMeses } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { ordenar } from "@/lib/gantt";

const TIPOS = ["escala", "ferias", "afastamento"];

export function LinhaDoTempoEscala() {
  const de = primeiroDoMes(somarMeses(hoje(), -5));
  const q = useQuery(consultaFaixas({ tipos: TIPOS, de }));
  const pessoas = useMemo(() => ordenar((q.data?.pessoas ?? []).filter((p) => p.faixas.length > 0), "nome"), [q.data]);
  const grupos = useMemo<GrupoGantt[]>(() => [{ titulo: "Todos", pessoas }], [pessoas]);
  if (q.isPending) return <span className="esqueleto h-96 rounded-3xl" />;
  if (q.isError) return <Aviso tom="perigo">{mensagemDeErro(q.error)}</Aviso>;
  if (pessoas.length === 0) return <Aviso tom="info">Ninguém na escala neste período.</Aviso>;
  return <Gantt pessoas={pessoas} de={de} variante="escala" grupos={grupos} rotulo="Linha do tempo da escala" />;
}
