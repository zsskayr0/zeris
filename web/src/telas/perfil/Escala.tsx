// Aba "Escala" do perfil (F2, fatia 2): o mês da pessoa num calendário pequeno, de segunda a domingo. Em cada dia, se
// trabalha (e em qual equipe), se saiu (falta, atestado, troca…) ou se entrou (extra, troca). O dia de trabalho leva ao
// detalhe do plantão na Escala. Quem trabalha é regra do servidor (`pessoa` do calendário com `pessoa_id`).
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Star } from "lucide-react";
import { comEfeito, soFacultativos } from "@/api/escala";
import { useState } from "react";
import { type DiaCalendario, consultaCalendario } from "@/api/calendario";
import type { PerfilCompleto } from "@/api/ficha";
import { Aviso } from "@/componentes/ui/aviso";
import { hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { Chip, EXPEDIENTE, MARCA, Marca, rotuloSaida } from "@/telas/escala/Calendario";
import { SeletorCompetencia } from "@/telas/ocorrencias/Competencia";
import { ddmm, rotuloCompetencia } from "@/telas/ocorrencias/entrada";

const SEMANA = ["seg", "ter", "qua", "qui", "sex", "sáb", "dom"];
/** Segunda = 0 … domingo = 6. */
const colunaDaSemana = (dia: string) => (new Date(`${dia}T12:00:00Z`).getUTCDay() + 6) % 7;

/** O texto do dia para o leitor de tela e o balão: "trabalha (PL1D)", "Atestado até 16/12", "extra"… */
function descrever(d: DiaCalendario): string {
  const p = d.pessoa;
  const partes = [ddmm(d.dia)];
  if (comEfeito(d.feriados)[0]) partes.push(`feriado: ${comEfeito(d.feriados)[0]!.nome}`);
  if (soFacultativos(d.feriados)[0]) partes.push(`facultativo: ${soFacultativos(d.feriados)[0]!.nome}`);
  if (p?.saida) partes.push(rotuloSaida(p.saida, d.dia));
  else if (p?.entrada) partes.push(`${p.entrada === "extra" ? "extra" : "troca"}${p.equipe_codigo ? ` (${p.equipe_codigo})` : ""}`);
  else if (p?.trabalha) partes.push(`trabalha${p.equipe_codigo ? ` (${p.equipe_codigo})` : ""}`);
  else partes.push("folga");
  if (p?.feriado_trabalhado) partes.push("feriado trabalhado");
  return partes.join(", ");
}

export function EscalaDaPessoa({ p }: { p: PerfilCompleto }) {
  const [competencia, setCompetencia] = useState(hoje().slice(0, 7));
  const cal = useQuery({ ...consultaCalendario({ competencia, pessoa_id: p.id }), placeholderData: (anterior) => anterior });
  const hj = hoje();
  const dias = cal.data?.dias ?? [];
  const vazios = dias[0] ? colunaDaSemana(dias[0].dia) : 0;
  const trabalhados = dias.filter((d) => d.pessoa?.trabalha).length;

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="text-sm text-texto-suave">
          {cal.data ? `${trabalhados} ${trabalhados === 1 ? "dia de trabalho" : "dias de trabalho"} em ${rotuloCompetencia(competencia)}.` : " "}
        </p>
        <SeletorCompetencia competencia={competencia} aoMudar={setCompetencia} />
      </div>
      {cal.isPending ? (
        <span className="esqueleto h-72 rounded-3xl" />
      ) : cal.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(cal.error)}</Aviso>
      ) : (
        <div className="max-w-xl rounded-3xl bg-superficie p-4 shadow-suave">
          <ol aria-label={`Escala de ${p.nome} em ${rotuloCompetencia(competencia)}`} className="grid grid-cols-7 gap-1">
            {SEMANA.map((s) => (
              <li key={s} aria-hidden className="pb-1 text-center text-xs font-semibold text-texto-fraco">
                {s}
              </li>
            ))}
            {Array.from({ length: vazios }, (_, i) => (
              <li key={`v${i}`} aria-hidden />
            ))}
            {dias.map((d) => {
              const x = d.pessoa;
              const equipe = d.plantoes[0]?.equipe.id ?? (d.expediente && (x?.escalada || x?.entrada) ? EXPEDIENTE : null);
              const conteudo = (
                <>
                  <span className={cn("text-xs tabular-nums", d.dia === hj ? "font-bold text-primaria" : "text-texto-suave")}>{Number(d.dia.slice(8))}</span>
                  <span aria-hidden className="flex h-5 items-center justify-center">
                    {x?.saida ? (
                      <Marca motivo={x.saida.motivo} />
                    ) : x?.entrada ? (
                      <Chip tom={x.entrada === "extra" ? "bg-sucesso-fundo text-sucesso" : MARCA.troca.tom}>{x.entrada === "extra" ? "+" : "T"}</Chip>
                    ) : x?.trabalha ? (
                      <span className="text-xs font-semibold text-primaria">{x.equipe_codigo ?? "•"}</span>
                    ) : null}
                  </span>
                  {comEfeito(d.feriados)[0] && <Star aria-hidden className="absolute top-1 right-1 size-3 text-aviso" />}
                  <span className="sr-only">{descrever(d)}</span>
                </>
              );
              const classe = cn(
                "relative flex h-14 flex-col items-center justify-between rounded-xl py-1.5",
                x?.trabalha ? "bg-primaria/10" : "bg-texto/3",
                d.dia === hj && "ring-2 ring-primaria/50",
              );
              return (
                <li key={d.dia}>
                  {equipe ? (
                    <Link
                      to="/escala"
                      search={{ visao: "mes", dia: d.dia, equipe } as never}
                      className={cn(classe, "transition-colors outline-none hover:bg-primaria/20 focus-visible:ring-2 focus-visible:ring-foco")}
                    >
                      {conteudo}
                    </Link>
                  ) : (
                    <span className={classe}>{conteudo}</span>
                  )}
                </li>
              );
            })}
          </ol>
        </div>
      )}
    </div>
  );
}
