// Ocorrências (ZERIS-FRONTEND §4, F2 fatia 1): competência no topo, filtros em chips, a visão "Atestados do mês" e a
// grade com a linha de entrada sempre no fim. No celular, cartões e "Lançar ocorrência" simples. Sem valores de VA/VT.
import { useQuery } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { ChevronLeft, ChevronRight, ClipboardPaste, Download, ShieldAlert } from "lucide-react";
import { useState } from "react";
import { consultaEu } from "@/api/consultas";
import { salvarArquivo } from "@/api/exportacao";
import { consultaTiposOcorrencia } from "@/api/ficha";
import { baixarAnexosAtestados, consultaGrade, type FiltroGrade } from "@/api/ocorrencias";
import { consultaEquipes } from "@/api/pessoas";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { ChipFiltro, NovoFiltro } from "@/componentes/ui/filtros";
import { Segmentos } from "@/componentes/ui/segmentos";
import { hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { rotuloCompetencia, somarCompetencia } from "@/telas/ocorrencias/entrada";
import { ColarLinhas } from "@/telas/ocorrencias/Colar";
import { Grade } from "@/telas/ocorrencias/Grade";

export type BuscaOcorrencias = {
  competencia?: string | undefined;
  visao?: "atestados" | undefined;
  tipo?: string[] | undefined;
  equipe?: string[] | undefined;
  origem?: string[] | undefined;
};
type CampoFiltro = "tipo" | "equipe" | "origem";

const ORIGENS = [
  { valor: "manual", rotulo: "Lançada aqui" },
  { valor: "legado_planilha", rotulo: "Planilha antiga" },
  { valor: "marqponto", rotulo: "Ponto" },
];

export function TelaOcorrencias() {
  const busca = useSearch({ strict: false }) as BuscaOcorrencias;
  const navigate = useNavigate();
  const { data: eu } = useQuery(consultaEu);
  const podeEditar = eu?.capacidades.editar_dados === true;
  const competencia = busca.competencia ?? hoje().slice(0, 7);
  // A Consulta não vê documentos de saúde: o filtro por atestado volta 403 para ela, então a visão nem aparece.
  const atestados = busca.visao === "atestados" && podeEditar;
  const mudar = (p: Partial<BuscaOcorrencias>) => void navigate({ to: "/ocorrencias", search: (s: BuscaOcorrencias) => ({ ...s, ...p }), replace: true } as never);

  const filtro: FiltroGrade = {
    competencia,
    tipo: busca.tipo,
    equipe: busca.equipe,
    origem: busca.origem,
    ...(atestados ? { efeito: ["atestado"] } : {}),
  };
  const [colando, setColando] = useState(false);
  const rotulo = `${atestados ? "Atestados" : "Ocorrências"} de ${rotuloCompetencia(competencia)}`;

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div className="flex flex-col gap-1">
          <h1 className="text-3xl font-bold tracking-tight">Ocorrências</h1>
          <p className="text-texto-suave">Faltas, atestados, extras e anotações, lançados linha a linha.</p>
        </div>
        <div role="group" aria-label="Competência" className="flex items-center gap-1 rounded-full bg-superficie p-1 shadow-suave">
          <button
            type="button"
            aria-label="Mês anterior"
            onClick={() => mudar({ competencia: somarCompetencia(competencia, -1) })}
            className="grid size-9 place-items-center rounded-full text-texto-suave hover:bg-texto/8 hover:text-texto"
          >
            <ChevronLeft aria-hidden className="size-4.5" />
          </button>
          <span aria-live="polite" className="min-w-24 text-center font-display text-lg font-semibold tabular-nums">
            {rotuloCompetencia(competencia)}
          </span>
          <button
            type="button"
            aria-label="Mês seguinte"
            onClick={() => mudar({ competencia: somarCompetencia(competencia, 1) })}
            className="grid size-9 place-items-center rounded-full text-texto-suave hover:bg-texto/8 hover:text-texto"
          >
            <ChevronRight aria-hidden className="size-4.5" />
          </button>
        </div>
      </div>

      <div className="flex flex-wrap items-center gap-2">
        {podeEditar && (
          <Segmentos
            rotulo="Visão"
            opcoes={[
              { valor: "todas", rotulo: "Todas" },
              { valor: "atestados", rotulo: "Atestados do mês" },
            ]}
            valor={atestados ? "atestados" : "todas"}
            aoMudar={(v) => mudar({ visao: v === "atestados" ? "atestados" : undefined })}
          />
        )}
        <Chips busca={busca} aoMudar={mudar} semTipo={atestados} />
        {podeEditar && (
          <Botao variante="secundaria" tamanho="pequeno" onClick={() => setColando(true)} className="ml-auto max-md:hidden">
            <ClipboardPaste aria-hidden className="size-4" />
            Colar linhas
          </Botao>
        )}
      </div>
      <ColarLinhas aberto={colando} aoFechar={() => setColando(false)} competencia={competencia} />

      {atestados && <ResumoAtestados filtro={filtro} competencia={competencia} podeBaixar={podeEditar} />}

      <div className="max-md:hidden">
        <Grade filtro={filtro} podeEditar={podeEditar} rotulo={rotulo} />
      </div>
      <div className="md:hidden">
        <Aviso tom="info">A grade completa fica no computador. No celular, a lista e o lançamento simples chegam nesta mesma fatia.</Aviso>
      </div>
    </div>
  );
}

function Chips({ busca, aoMudar, semTipo }: { busca: BuscaOcorrencias; aoMudar: (p: Partial<BuscaOcorrencias>) => void; semTipo: boolean }) {
  const { data: tipos = [] } = useQuery(consultaTiposOcorrencia);
  const { data: equipes = [] } = useQuery(consultaEquipes);
  const opcoes: Record<CampoFiltro, { titulo: string; itens: Array<{ valor: string; rotulo: string }> }> = {
    tipo: { titulo: "Tipo", itens: tipos.filter((t) => t.ativo).map((t) => ({ valor: t.id, rotulo: t.nome })) },
    equipe: { titulo: "Equipe", itens: equipes.map((e) => ({ valor: e.id, rotulo: e.codigo })) },
    origem: { titulo: "Origem", itens: ORIGENS },
  };
  const campos = semTipo ? (["equipe", "origem"] as const) : (["tipo", "equipe", "origem"] as const);
  const disponiveis = Object.fromEntries(campos.map((c) => [c, opcoes[c]])) as typeof opcoes;
  const ativos = campos.filter((c) => busca[c]?.length);
  return (
    <>
      {ativos.map((c) => (
        <ChipFiltro key={c} titulo={opcoes[c].titulo} itens={opcoes[c].itens} escolhidos={busca[c] ?? []} aoMudar={(v) => aoMudar({ [c]: v.length ? v : undefined })} />
      ))}
      <NovoFiltro campos={disponiveis} ativos={ativos} aoEscolher={(c, v) => aoMudar({ [c]: v })} />
    </>
  );
}

/** "Atestados do mês": quantos, quantos sem anexo (pendência leve) e o ZIP dos anexos, com o aviso de registro. */
function ResumoAtestados({ filtro, competencia, podeBaixar }: { filtro: FiltroGrade; competencia: string; podeBaixar: boolean }) {
  const avisar = useAvisar();
  const { data } = useQuery(consultaGrade(filtro));
  const [baixando, setBaixando] = useState(false);
  const itens = data?.itens ?? [];
  const semAnexo = itens.filter((l) => l.sem_anexo).length;
  const comAnexo = itens.filter((l) => l.anexos > 0).length;
  async function baixar() {
    setBaixando(true);
    try {
      const { arquivo, nome } = await baixarAnexosAtestados(competencia);
      salvarArquivo(arquivo, nome);
      avisar(`Anexos baixados: ${nome}. O acesso ficou registrado.`, "sucesso");
    } catch (e) {
      avisar(mensagemDeErro(e) ?? "Não foi possível baixar os anexos.", "perigo");
    } finally {
      setBaixando(false);
    }
  }
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl bg-superficie px-4 py-3 shadow-suave">
      <p className="text-sm">
        <span className="font-semibold tabular-nums">{itens.length}</span> {itens.length === 1 ? "atestado" : "atestados"} em {rotuloCompetencia(competencia)}, contando os que
        começaram antes ou terminam depois
        {semAnexo > 0 && (
          <>
            {" · "}
            <span className="text-aviso">
              {semAnexo} sem anexo
            </span>
          </>
        )}
        .
      </p>
      {podeBaixar && (
        <div className="flex items-center gap-3">
          <span className="flex items-center gap-1.5 text-xs text-texto-fraco">
            <ShieldAlert aria-hidden className="size-4" />
            Documento de saúde: o acesso fica registrado.
          </span>
          <Botao tamanho="pequeno" variante="secundaria" onClick={() => void baixar()} carregando={baixando} disabled={comAnexo === 0}>
            <Download aria-hidden className="size-4" />
            Baixar anexos ({comAnexo})
          </Botao>
        </div>
      )}
    </div>
  );
}
