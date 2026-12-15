// Linha do tempo (todos): o que aconteceu na casa, do mais recente para o mais antigo. Filtros na URL.
import { useQuery } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { useMemo, useState } from "react";
import { consultaDepartamentos } from "@/api/ficha";
import { consultaFaixas, consultaLinhaDoTempo } from "@/api/linhaDoTempo";
import { consultaEquipeDeHoje } from "@/api/pessoas";
import { Gantt } from "@/componentes/pessoas/Gantt";
import { LinhaDoTempo } from "@/componentes/pessoas/LinhaDoTempo";
import { Botao } from "@/componentes/ui/botao";
import { ChipFiltro, NovoFiltro } from "@/componentes/ui/filtros";
import { Segmentos } from "@/componentes/ui/segmentos";
import { Seletor } from "@/componentes/ui/seletor";
import { hoje, somarDias } from "@/lib/datas";
import { type OrdemGantt, ordenar } from "@/lib/gantt";
import { mensagemDeErro } from "@/lib/erros";

export type BuscaLinhaDoTempo = {
  /** Sem valor = Gráfico (o padrão). */
  vista?: "lista" | undefined;
  ordem?: "admissao" | "departamento" | undefined;
  periodo?: "30" | "90" | "ano" | undefined;
  tipos?: string[] | undefined;
  departamento?: string | undefined;
  pessoa?: string | undefined;
};

const PERIODOS = [
  { valor: "tudo", rotulo: "Tudo" },
  { valor: "ano", rotulo: "Este ano" },
  { valor: "90", rotulo: "90 dias" },
  { valor: "30", rotulo: "30 dias" },
] as const;

export const TIPOS_FILTRO = [
  { valor: "admissao,readmissao", rotulo: "Admissões" },
  { valor: "desligamento", rotulo: "Desligamentos" },
  { valor: "cargo", rotulo: "Cargo" },
  { valor: "escala", rotulo: "Escala" },
  { valor: "departamento", rotulo: "Departamento" },
  { valor: "salario", rotulo: "Salário" },
  { valor: "ferias", rotulo: "Férias" },
  { valor: "afastamento", rotulo: "Afastamentos" },
];

function inicioDoPeriodo(p: BuscaLinhaDoTempo["periodo"]): string | undefined {
  const h = hoje();
  if (p === "30") return somarDias(h, -30);
  if (p === "90") return somarDias(h, -90);
  if (p === "ano") return `${h.slice(0, 4)}-01-01`;
  return undefined;
}

/** Os tipos de evento do filtro viram tipos de faixa; sem escolha, as faixas que o gráfico desenha. */
const FAIXAS_DO_GRAFICO = ["vinculo", "cargo", "escala", "ferias", "afastamento"];
function tiposDeFaixa(tipos: string[]): string[] {
  if (tipos.length === 0) return FAIXAS_DO_GRAFICO;
  const f = tipos.map((t) => (t === "admissao" || t === "readmissao" || t === "desligamento" ? "vinculo" : t));
  return [...new Set(f)];
}

export function TelaLinhaDoTempo() {
  const busca = useSearch({ strict: false }) as BuscaLinhaDoTempo;
  const navigate = useNavigate();
  const mudar = (p: Partial<BuscaLinhaDoTempo>) => void navigate({ to: "/linha-do-tempo", search: (s: BuscaLinhaDoTempo) => ({ ...s, ...p }), replace: true } as never);
  const [por, setPor] = useState(50);
  const { data: departamentos } = useQuery(consultaDepartamentos);
  const { data: equipe } = useQuery(consultaEquipeDeHoje());
  const tipos = (busca.tipos ?? []).flatMap((t) => t.split(","));
  const grafico = busca.vista !== "lista";
  const de = inicioDoPeriodo(busca.periodo);
  const q = useQuery({
    ...consultaLinhaDoTempo({ de, tipos, departamento: busca.departamento, pessoa: busca.pessoa, porPagina: por }),
    enabled: !grafico,
  });
  const qf = useQuery({
    ...consultaFaixas({ de, tipos: tiposDeFaixa(tipos), departamento: busca.departamento, pessoa: busca.pessoa }),
    enabled: grafico,
  });
  const ordenadas = useMemo(() => ordenar(qf.data?.pessoas ?? [], (busca.ordem ?? "nome") as OrdemGantt), [qf.data, busca.ordem]);
  const pessoas = useMemo(() => [{ valor: "", rotulo: "Todas as pessoas" }, ...(equipe ?? []).map((p) => ({ valor: p.id, rotulo: p.nome }))], [equipe]);
  const deptos = useMemo(() => [{ valor: "", rotulo: "Todos os departamentos" }, ...(departamentos ?? []).filter((d) => d.ativo).map((d) => ({ valor: d.id, rotulo: d.nome }))], [departamentos]);
  const ativos = busca.tipos?.length ? (["tipos"] as const) : [];

  return (
    <div className="flex flex-col gap-5">
      <h1 className="text-3xl font-bold tracking-tight">Linha do tempo</h1>
      <div className="flex flex-wrap items-center gap-2">
        <Segmentos
          rotulo="Visão"
          opcoes={[
            { valor: "grafico", rotulo: "Gráfico" },
            { valor: "lista", rotulo: "Lista" },
          ]}
          valor={grafico ? "grafico" : "lista"}
          aoMudar={(v) => mudar({ vista: v === "lista" ? "lista" : undefined })}
        />
        <Segmentos
          rotulo="Período"
          opcoes={PERIODOS}
          valor={busca.periodo ?? "tudo"}
          aoMudar={(v) => mudar({ periodo: v === "tudo" ? undefined : v })}
        />
        <div className="w-60">
          <Seletor rotulo="Pessoa" opcoes={pessoas} valor={busca.pessoa ?? ""} aoMudar={(v) => mudar({ pessoa: v || undefined })} />
        </div>
        <div className="w-60">
          <Seletor rotulo="Departamento" opcoes={deptos} valor={busca.departamento ?? ""} aoMudar={(v) => mudar({ departamento: v || undefined })} />
        </div>
        {grafico && (
          <div className="w-44">
            <Seletor
              rotulo="Ordem"
              opcoes={[
                { valor: "nome", rotulo: "Ordem: nome" },
                { valor: "admissao", rotulo: "Ordem: admissão" },
                { valor: "departamento", rotulo: "Ordem: departamento" },
              ]}
              valor={busca.ordem ?? "nome"}
              aoMudar={(v) => mudar({ ordem: v === "nome" ? undefined : v })}
            />
          </div>
        )}
        {ativos.map((c) => (
          <ChipFiltro key={c} titulo="Tipos" itens={TIPOS_FILTRO} escolhidos={busca.tipos ?? []} aoMudar={(v) => mudar({ tipos: v.length ? v : undefined })} />
        ))}
        <NovoFiltro campos={{ tipos: { titulo: "Tipos", itens: TIPOS_FILTRO } }} ativos={[...ativos]} aoEscolher={(_, v) => mudar({ tipos: v })} />
      </div>
      {grafico && (
        <>
          {qf.isPending ? (
            <p className="py-8 text-center text-texto-suave">Carregando…</p>
          ) : qf.error ? (
            <p role="alert" className="py-8 text-center text-perigo">{mensagemDeErro(qf.error)}</p>
          ) : ordenadas.length === 0 ? (
            <p className="py-8 text-center text-texto-suave">Nada por aqui.</p>
          ) : (
            <Gantt pessoas={ordenadas} de={de} />
          )}
        </>
      )}
      {grafico ? null : q.isPending ? (
        <p className="py-8 text-center text-texto-suave">Carregando…</p>
      ) : q.error ? (
        <p role="alert" className="py-8 text-center text-perigo">{mensagemDeErro(q.error)}</p>
      ) : q.data.itens.length === 0 ? (
        <p className="py-8 text-center text-texto-suave">Nada por aqui.</p>
      ) : (
        <>
          <LinhaDoTempo eventos={q.data.itens} comPessoa />
          {q.data.total > q.data.itens.length && por < 200 && (
            <Botao variante="fantasma" className="self-center" onClick={() => setPor((n) => Math.min(200, n + 50))}>
              Mostrar mais
            </Botao>
          )}
        </>
      )}
    </div>
  );
}
