// Configurações › Instituição › Feriados (F1, fatia 2). O feriado tira o dia do expediente 5x2 e aparece no "Agora";
// o plantão 12x36 não muda. Nada vem pré-carregado: as sugestões (nacionais de data fixa, com a norma citada pelo
// servidor) só entram quando a Direção confirma, uma a uma. Qualquer papel lê; só a Direção grava.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { CalendarOff, Check, ChevronLeft, ChevronRight, Plus } from "lucide-react";
import { useState } from "react";
import { eErroApi } from "@/api/cliente";
import {
  type AbrangenciaFeriado,
  alterarFeriado,
  consultaFeriados,
  consultaSugestoesFeriados,
  criarFeriado,
  excluirFeriado,
  type Feriado,
  ROTULO_ABRANGENCIA,
  type SugestaoFeriado,
} from "@/api/escala";
import { Cabecalho } from "@/componentes/config/pecas";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Segmentos } from "@/componentes/ui/segmentos";
import { formatarData, hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { ErroLista, Grupo } from "@/telas/Cadastros";

const semana = new Intl.DateTimeFormat("pt-BR", { timeZone: "UTC", weekday: "short" });
const diaDaSemana = (d: string) => semana.format(new Date(`${d}T12:00:00Z`)).replace(".", "");

const OPCOES_ABRANGENCIA = (Object.keys(ROTULO_ABRANGENCIA) as AbrangenciaFeriado[]).map((valor) => ({ valor, rotulo: ROTULO_ABRANGENCIA[valor] }));

function DataFeriado({ data }: { data: string }) {
  return (
    <span className="flex w-14 shrink-0 flex-col items-center rounded-xl bg-primaria-fundo py-1 text-primaria">
      <span className="text-lg leading-tight font-semibold tabular-nums">{data.slice(8, 10)}/{data.slice(5, 7)}</span>
      <span className="text-xs">{diaDaSemana(data)}</span>
    </span>
  );
}

function mensagemFeriado(e: unknown): string | null {
  if (eErroApi(e, 409, "feriado_existente")) return "Já há um feriado nesta data.";
  if (eErroApi(e, 409, "registro_alterado")) return "Alguém alterou este feriado enquanto você editava. Feche e abra de novo.";
  return mensagemDeErro(e);
}

export function TelaFeriados() {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [ano, setAno] = useState(() => Number(hoje().slice(0, 4)));
  const feriados = useQuery(consultaFeriados(ano));
  const sugestoes = useQuery(consultaSugestoesFeriados(ano));
  const [novo, setNovo] = useState(false);
  const [aberto, setAberto] = useState<string | null>(null);
  const [cadastrando, setCadastrando] = useState<string | null>(null);
  const [erroSugestao, setErroSugestao] = useState<string | null>(null);
  const feriado = feriados.data?.find((f) => f.id === aberto) ?? null;

  const recarregar = () => {
    void qc.invalidateQueries({ queryKey: ["feriados"] });
    void qc.invalidateQueries({ queryKey: ["escala"] });
  };

  async function cadastrar(s: SugestaoFeriado) {
    setCadastrando(s.data);
    setErroSugestao(null);
    try {
      await criarFeriado({ data: s.data, nome: s.nome, abrangencia: s.abrangencia });
      recarregar();
      avisar(`${s.nome} cadastrado em ${formatarData(s.data)}.`);
    } catch (e) {
      setErroSugestao(mensagemFeriado(e));
    } finally {
      setCadastrando(null);
    }
  }

  return (
    <div className="flex flex-col gap-6">
      <Cabecalho titulo="Feriados">
        <Botao tamanho="pequeno" onClick={() => setNovo(true)}>
          <Plus aria-hidden className="size-3.5" />
          Novo feriado
        </Botao>
      </Cabecalho>
      <p className="-mt-3 text-sm text-texto-suave">O feriado tira o dia do expediente de segunda a sexta e aparece no “Agora”. O plantão 12x36 não muda.</p>
      <div role="group" aria-label="Ano" className="flex items-center gap-2">
        <Botao variante="fantasma" tamanho="pequeno" aria-label="Ano anterior" onClick={() => setAno((a) => a - 1)}>
          <ChevronLeft aria-hidden className="size-4" />
        </Botao>
        <span aria-live="polite" className="min-w-14 text-center text-lg font-semibold tabular-nums">
          {ano}
        </span>
        <Botao variante="fantasma" tamanho="pequeno" aria-label="Próximo ano" onClick={() => setAno((a) => a + 1)}>
          <ChevronRight aria-hidden className="size-4" />
        </Botao>
      </div>

      {feriados.isError ? (
        <ErroLista erro={feriados.error} />
      ) : (
        <Grupo titulo={`Feriados de ${ano}`}>
          {feriados.isPending ? (
            <p className="px-1 text-sm text-texto-fraco">Carregando…</p>
          ) : feriados.data.length === 0 ? (
            <p className="flex items-center gap-2 rounded-2xl bg-superficie px-4 py-3 text-sm text-texto-suave">
              <CalendarOff aria-hidden className="size-4" />
              Nenhum feriado cadastrado em {ano}.
            </p>
          ) : (
            <ul className="flex flex-col gap-1 rounded-2xl bg-superficie p-1.5">
              {feriados.data.map((f) => (
                <li key={f.id}>
                  <button
                    type="button"
                    onClick={() => setAberto(f.id)}
                    aria-label={`Editar ${f.nome}, ${formatarData(f.data)}`}
                    className="flex w-full items-center gap-3 rounded-xl px-2 py-2 text-left transition-all duration-200 ease-mola hover:bg-texto/4 active:scale-99"
                  >
                    <DataFeriado data={f.data} />
                    <span className="flex min-w-0 flex-1 flex-col">
                      <span className="truncate font-medium">{f.nome}</span>
                      <span className="text-sm text-texto-suave">{ROTULO_ABRANGENCIA[f.abrangencia]}</span>
                    </span>
                    <ChevronRight aria-hidden className="size-5 shrink-0 text-texto-fraco" />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </Grupo>
      )}

      <Grupo titulo="Sugestões: nacionais de data fixa">
        <p className="px-1 text-sm text-texto-suave">Nada entra sozinho. Confira a norma citada e cadastre um a um.</p>
        {erroSugestao && <Aviso tom="perigo">{erroSugestao}</Aviso>}
        {sugestoes.isError ? (
          <ErroLista erro={sugestoes.error} />
        ) : sugestoes.isPending ? (
          <p className="px-1 text-sm text-texto-fraco">Carregando…</p>
        ) : (
          <ul aria-label="Sugestões" className="flex flex-col gap-1 rounded-2xl bg-superficie p-1.5">
            {sugestoes.data.map((s) => (
              <li key={s.data} className="flex items-center gap-3 px-2 py-2">
                <DataFeriado data={s.data} />
                <span className="flex min-w-0 flex-1 flex-col">
                  <span className="font-medium">{s.nome}</span>
                  <span className="text-xs text-texto-fraco">Fonte: {s.fonte}</span>
                </span>
                {s.cadastrado ? (
                  <span className="flex shrink-0 items-center gap-1 text-sm text-sucesso">
                    <Check aria-hidden className="size-4" />
                    <span className="text-texto-suave">Cadastrado</span>
                  </span>
                ) : (
                  <Botao
                    variante="secundaria"
                    tamanho="pequeno"
                    carregando={cadastrando === s.data}
                    aria-label={`Cadastrar ${s.nome}`}
                    onClick={() => void cadastrar(s)}
                  >
                    Cadastrar
                  </Botao>
                )}
              </li>
            ))}
          </ul>
        )}
      </Grupo>

      <Dialogo aberto={novo} aoFechar={() => setNovo(false)} titulo="Novo feriado" className="md:w-lg">
        {novo && <FormFeriado ano={ano} aoFechar={() => setNovo(false)} aoSalvar={recarregar} />}
      </Dialogo>
      <Dialogo aberto={feriado !== null} aoFechar={() => setAberto(null)} titulo={feriado?.nome ?? ""} descricao={feriado ? formatarData(feriado.data) : undefined} className="md:w-lg">
        {feriado && <FormFeriado ano={ano} feriado={feriado} aoFechar={() => setAberto(null)} aoSalvar={recarregar} />}
      </Dialogo>
    </div>
  );
}

/** Criar (sem `feriado`) ou corrigir: data, nome e abrangência; na edição, excluir com confirmação na própria janela. */
function FormFeriado({ ano, feriado, aoFechar, aoSalvar }: { ano: number; feriado?: Feriado; aoFechar: () => void; aoSalvar: () => void }) {
  const avisar = useAvisar();
  const hj = hoje();
  const [data, setData] = useState<string | null>(feriado?.data ?? (hj.startsWith(`${ano}-`) ? hj : `${ano}-01-01`));
  const [nome, setNome] = useState(feriado?.nome ?? "");
  const [abrangencia, setAbrangencia] = useState<AbrangenciaFeriado>(feriado?.abrangencia ?? "municipal");
  const [erros, setErros] = useState<{ data?: string; nome?: string; geral?: string }>({});
  const [salvando, setSalvando] = useState(false);
  const [confirmarExclusao, setConfirmarExclusao] = useState(false);

  async function enviar() {
    const e: typeof erros = {};
    if (!data) e.data = "Informe a data.";
    if (!nome.trim()) e.nome = "Informe o nome do feriado.";
    setErros(e);
    if (Object.keys(e).length || !data) return;
    setSalvando(true);
    try {
      if (feriado) await alterarFeriado(feriado.id, { data, nome: nome.trim(), abrangencia, versao: feriado.versao });
      else await criarFeriado({ data, nome: nome.trim(), abrangencia });
      aoSalvar();
      aoFechar();
      avisar(feriado ? "Feriado salvo." : `Feriado cadastrado em ${formatarData(data)}.`);
    } catch (x) {
      if (eErroApi(x, 409, "feriado_existente")) setErros({ data: "Já há um feriado nesta data." });
      else setErros({ geral: mensagemFeriado(x) ?? undefined });
    } finally {
      setSalvando(false);
    }
  }

  async function excluir() {
    if (!feriado) return;
    setSalvando(true);
    try {
      await excluirFeriado(feriado.id);
      aoSalvar();
      aoFechar();
      avisar("Feriado excluído.");
    } catch (x) {
      setErros({ geral: mensagemFeriado(x) ?? undefined });
      setSalvando(false);
    }
  }

  return (
    <form
      noValidate
      onSubmit={(e) => {
        e.preventDefault();
        void enviar();
      }}
      className="flex flex-col gap-4"
    >
      <CampoData rotulo="Data" valor={data} aoMudar={setData} erro={erros.data} />
      <Campo rotulo="Nome" autoComplete="off" value={nome} onChange={(e) => setNome(e.target.value)} erro={erros.nome} />
      <div className="flex flex-col gap-1.5">
        <span className="text-sm font-medium">Abrangência</span>
        <Segmentos rotulo="Abrangência" opcoes={OPCOES_ABRANGENCIA} valor={abrangencia} aoMudar={setAbrangencia} className="w-full" />
      </div>
      {erros.geral && <Aviso tom="perigo">{erros.geral}</Aviso>}
      <div className="flex flex-wrap items-center justify-between gap-2">
        {feriado ? (
          confirmarExclusao ? (
            <span className="flex flex-wrap items-center gap-2">
              <span className="text-sm text-texto-suave">Excluir este feriado?</span>
              <Botao type="button" variante="perigo" tamanho="pequeno" carregando={salvando} onClick={() => void excluir()}>
                Excluir
              </Botao>
              <Botao type="button" variante="fantasma" tamanho="pequeno" onClick={() => setConfirmarExclusao(false)}>
                Manter
              </Botao>
            </span>
          ) : (
            <Botao type="button" variante="fantasma" tamanho="pequeno" onClick={() => setConfirmarExclusao(true)}>
              Excluir feriado
            </Botao>
          )
        ) : (
          <span />
        )}
        <Botao type="submit" carregando={salvando && !confirmarExclusao}>
          {feriado ? "Salvar" : "Cadastrar feriado"}
        </Botao>
      </div>
    </form>
  );
}
