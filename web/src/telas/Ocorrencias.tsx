// Ocorrências (ZERIS-FRONTEND §4, F2 fatia 1): competência no topo, filtros em chips, a visão "Atestados do mês" e a
// grade com a linha de entrada sempre no fim. No celular, cartões e "Lançar ocorrência" simples. Sem valores de VA/VT.
import { useQuery } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { CalendarDays, ClipboardPaste, List, Download, FileSpreadsheet, Plus, ShieldAlert, X } from "lucide-react";
import { useMemo, useState } from "react";
import { consultaEu } from "@/api/consultas";
import { salvarArquivo } from "@/api/exportacao";
import { consultaTiposOcorrencia } from "@/api/ficha";
import { baixarAnexosAtestados, consultaGrade, exportarOcorrencias, type FiltroGrade, type LinhaGrade } from "@/api/ocorrencias";
import { consultaEquipes, consultaPessoa, consultaPessoas, ROTULO_VISAO, type Visao } from "@/api/pessoas";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Dica } from "@/componentes/ui/dica";
import { ChipFiltro, NovoFiltro } from "@/componentes/ui/filtros";
import { Segmentos } from "@/componentes/ui/segmentos";
import { hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { ListaCelular, useCelular } from "@/telas/ocorrencias/Celular";
import { ColarLinhas } from "@/telas/ocorrencias/Colar";
import { SeletorCompetencia } from "@/telas/ocorrencias/Competencia";
import { rotuloCompetencia } from "@/telas/ocorrencias/entrada";
import { ListaOcorrencias } from "@/telas/ocorrencias/Lista";
import { MesOcorrencias } from "@/telas/ocorrencias/Mes";
import { DetalheOcorrencia } from "@/telas/ocorrencias/Detalhe";
import { editavelNoPopup, PopupOcorrencia } from "@/telas/ocorrencias/Popup";
import type { Aba } from "@/telas/PessoaPerfil";
import { PainelPessoa } from "@/telas/pessoas/Painel";

export type BuscaOcorrencias = {
  competencia?: string | undefined;
  visao?: "atestados" | undefined;
  tipo?: string[] | undefined;
  equipe?: string[] | undefined;
  origem?: string[] | undefined;
  /** Só as ocorrências desta pessoa. */
  pessoa?: string | undefined;
  /** Situação das pessoas na lista; Ativos por padrão. */
  quem?: Visao | undefined;
  vista?: "mes" | undefined;
  modo?: "pessoa" | undefined;
  /** Janela da pessoa aberta por cima da lista (a mesma de Pessoas). */
  p?: string | undefined;
  ficha?: Aba | undefined;
};
type CampoFiltro = "tipo" | "equipe" | "origem";

const GRUPOS: Visao[] = ["equipe_atual", "afastados", "externos", "desligados", "todos"];

const ORIGENS = [
  { valor: "manual", rotulo: "Lançada aqui" },
  { valor: "importacao", rotulo: "Importada" },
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

  const celular = useCelular();
  const filtro: FiltroGrade = {
    competencia,
    tipo: busca.tipo,
    equipe: busca.equipe,
    origem: busca.origem,
    pessoa: busca.pessoa,
    ...(atestados ? { efeito: ["atestado"] } : {}),
  };
  // Quem aparece: Ativos por padrão, como em Pessoas. Quem está fora do recorte continua a um clique ("Todos"), e a
  // linha avisa quantas ocorrências ficaram de fora. Ao filtrar por uma pessoa, nada é recortado.
  const quem: Visao = busca.pessoa ? "todos" : (busca.quem ?? "equipe_atual");
  const grupo = useQuery({ ...consultaPessoas({ visao: quem }), enabled: quem !== "todos" });
  const ids = useMemo(() => (grupo.data ? new Set(grupo.data.map((x) => x.id)) : null), [grupo.data]);
  const visivel = useMemo(() => (quem === "todos" || !ids ? undefined : (l: LinhaGrade) => (l.pessoa_id ? ids.has(l.pessoa_id) : quem === "externos")), [quem, ids]);
  const { data: doFiltro } = useQuery(consultaGrade(filtro));
  const ocultas = visivel && doFiltro ? doFiltro.itens.filter((l) => !visivel(l)).length : 0;
  const avisar = useAvisar();
  async function exportar(formato: "csv" | "xlsx") {
    try {
      const { arquivo, nome } = await exportarOcorrencias(filtro, formato);
      salvarArquivo(arquivo, nome);
      avisar(`Arquivo gerado: ${nome}.`, "sucesso");
    } catch (e) {
      avisar(mensagemDeErro(e) ?? "Não foi possível exportar.", "perigo");
    }
  }
  const [colando, setColando] = useState(false);
  const [popup, setPopup] = useState<{ linha: LinhaGrade | null } | null>(null);
  const [detalhe, setDetalhe] = useState<LinhaGrade | null>(null);
  const { data: doMes } = useQuery(consultaGrade({ competencia }));
  const rotulo = `${atestados ? "Atestados" : "Ocorrências"} de ${rotuloCompetencia(competencia)}`;

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div className="flex flex-col gap-1">
          <h1 className="text-3xl font-bold tracking-tight">Ocorrências</h1>
        </div>
        <div className="flex items-center gap-3">
          <SeletorCompetencia competencia={competencia} aoMudar={(c) => mudar({ competencia: c })} />
          {podeEditar && !celular && (
            <Botao onClick={() => setPopup({ linha: null })}>
              <Plus aria-hidden className="size-4" />
              Nova ocorrência
            </Botao>
          )}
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
        <Segmentos
          rotulo="Vista"
          opcoes={[
            { valor: "lista", rotulo: "Lista", icone: <List aria-hidden className="size-4" /> },
            { valor: "mes", rotulo: "Mês", icone: <CalendarDays aria-hidden className="size-4" /> },
          ]}
          valor={busca.vista === "mes" ? "mes" : "lista"}
          aoMudar={(v) => mudar({ vista: v === "mes" ? "mes" : undefined, modo: undefined })}
        />
        {busca.vista === "mes" && !celular && (
          <Segmentos
            rotulo="Mês como"
            opcoes={[
              { valor: "calendario", rotulo: "Calendário" },
              { valor: "pessoa", rotulo: "Por pessoa" },
            ]}
            valor={busca.modo === "pessoa" ? "pessoa" : "calendario"}
            aoMudar={(v) => mudar({ modo: v === "pessoa" ? "pessoa" : undefined })}
          />
        )}
        <Segmentos
          rotulo="Quem"
          opcoes={GRUPOS.map((v) => ({ valor: v, rotulo: ROTULO_VISAO[v] }))}
          valor={quem}
          aoMudar={(v) => mudar({ quem: v === "equipe_atual" ? undefined : v })}
          className="max-md:w-full"
        />
        <Chips busca={busca} aoMudar={mudar} semTipo={atestados} />
        {busca.pessoa && <ChipPessoa id={busca.pessoa} aoTirar={() => mudar({ pessoa: undefined })} />}
        {podeEditar && (
          <div className="ml-auto flex gap-2 max-md:hidden">
            <Botao variante="fantasma" tamanho="pequeno" onClick={() => void navigate({ to: "/ocorrencias/importar" } as never)}>
              <FileSpreadsheet aria-hidden className="size-4" />
              Importar ocorrências
            </Botao>
            <Dica texto="Exporta o mês com os filtros de tipo, plantão, origem e pessoa" lado="abaixo-fim">
              <Botao variante="fantasma" tamanho="pequeno" onClick={() => void exportar("csv")}>
                <Download aria-hidden className="size-4" />
                Exportar CSV
              </Botao>
            </Dica>
            <Dica texto="Exporta o mês com os filtros de tipo, plantão, origem e pessoa" lado="abaixo-fim">
              <Botao variante="fantasma" tamanho="pequeno" onClick={() => void exportar("xlsx")}>
                <Download aria-hidden className="size-4" />
                Exportar planilha
              </Botao>
            </Dica>
            <Botao variante="secundaria" tamanho="pequeno" onClick={() => setColando(true)}>
              <ClipboardPaste aria-hidden className="size-4" />
              Colar linhas
            </Botao>
          </div>
        )}
      </div>
      <ColarLinhas aberto={colando} aoFechar={() => setColando(false)} competencia={competencia} />

      {ocultas > 0 && (
        <p role="status" className="flex flex-wrap items-center gap-x-2 text-sm text-texto-suave">
          {ocultas} {ocultas === 1 ? "ocorrência de outra situação está fora" : "ocorrências de outras situações estão fora"} do filtro {ROTULO_VISAO[quem]}.
          <button type="button" onClick={() => mudar({ quem: "todos" })} className="rounded font-medium text-primaria hover:underline">
            Ver todas
          </button>
        </p>
      )}

      {atestados && <ResumoAtestados filtro={filtro} competencia={competencia} podeBaixar={podeEditar} />}

      {grupo.isPending && quem !== "todos" ? (
        <span className="esqueleto h-48 rounded-3xl" />
      ) : busca.vista === "mes" ? (
        <MesOcorrencias filtro={filtro} visivel={visivel} modo={busca.modo} celular={celular} aoAbrir={setDetalhe} />
      ) : celular ? (
        <ListaCelular filtro={filtro} visivel={visivel} podeEditar={podeEditar} aoAbrir={setDetalhe} aoPessoa={(pessoa) => mudar({ pessoa })} />
      ) : (
        <>
          <h2 className="sr-only">{rotulo}</h2>
          <ListaOcorrencias filtro={filtro} visivel={visivel} aoAbrir={setDetalhe} aoPessoa={(pessoa) => mudar({ pessoa })} />
        </>
      )}
      <DetalheOcorrencia
        linha={detalhe}
        podeEditar={podeEditar}
        editavel={!!detalhe && editavelNoPopup(detalhe)}
        aoFechar={() => setDetalhe(null)}
        aoEditar={(linha) => {
          setDetalhe(null);
          setPopup({ linha });
        }}
        aoVerPessoa={(p) => {
          setDetalhe(null);
          mudar({ p });
        }}
        aoFiltrarPessoa={(pessoa) => {
          setDetalhe(null);
          mudar({ pessoa });
        }}
      />
      {busca.p && <PainelPessoa id={busca.p} aba={busca.ficha} aoMudarAba={(ficha) => mudar({ ficha })} aoTrocarPessoa={(p) => mudar({ p })} aoFechar={() => mudar({ p: undefined, ficha: undefined })} />}
      <PopupOcorrencia aberto={!!popup} aoFechar={() => setPopup(null)} competencia={competencia} linha={popup?.linha ?? null} linhasDoMes={doMes?.itens ?? []} />
    </div>
  );
}

/** "Pessoa é Ana Exemplo ×": o filtro que "Ocorrências de …" liga, guardado na URL. */
function ChipPessoa({ id, aoTirar }: { id: string; aoTirar: () => void }) {
  const { data } = useQuery(consultaPessoa(id));
  return (
    <div className="anima-item flex h-8 items-center rounded-full bg-primaria-fundo text-sm text-primaria">
      <span className="flex h-full items-center gap-1 pr-1 pl-3">
        <span className="font-normal text-texto-suave">Pessoa é</span>
        <span className="max-w-48 truncate font-semibold">{data?.nome ?? "…"}</span>
      </span>
      <button type="button" aria-label="Tirar o filtro Pessoa" onClick={aoTirar} className="mr-1 grid size-6 place-items-center rounded-full transition-colors hover:bg-primaria/15">
        <X aria-hidden className="size-3.5" />
      </button>
    </div>
  );
}

function Chips({ busca, aoMudar, semTipo }: { busca: BuscaOcorrencias; aoMudar: (p: Partial<BuscaOcorrencias>) => void; semTipo: boolean }) {
  const { data: tipos = [] } = useQuery(consultaTiposOcorrencia);
  const { data: equipes = [] } = useQuery(consultaEquipes);
  const opcoes: Record<CampoFiltro, { titulo: string; itens: Array<{ valor: string; rotulo: string }> }> = {
    tipo: { titulo: "Tipo", itens: tipos.filter((t) => t.ativo).map((t) => ({ valor: t.id, rotulo: t.nome })) },
    equipe: { titulo: "Plantão", itens: equipes.map((e) => ({ valor: e.id, rotulo: e.codigo })) },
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
