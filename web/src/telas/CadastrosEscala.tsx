// Configurações › Instituição › Feriados (F1, fatia 2). O feriado tira o dia do expediente 5x2 e aparece no "Agora";
// o plantão 12x36 não muda. Nada vem pré-carregado: as sugestões (nacionais de data fixa, com a norma citada pelo
// servidor) só entram quando a Direção confirma, uma a uma. Qualquer papel lê; só a Direção grava.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { CalendarOff, Check, ChevronLeft, ChevronRight, Plus } from "lucide-react";
import { useState } from "react";
import { consultaEu } from "@/api/consultas";
import { eErroApi } from "@/api/cliente";
import {
  type AbrangenciaFeriado,
  alterarFeriado,
  consultaFeriados,
  consultaLocal,
  consultaSugestoesFeriados,
  criarFeriado,
  excluirFeriado,
  type Feriado,
  ROTULO_ABRANGENCIA,
  ROTULO_TIPO_FERIADO,
  type SugestaoFeriado,
  type TipoFeriado,
} from "@/api/escala";
import { Cabecalho } from "@/componentes/config/pecas";
import { SeletorMunicipio, SeletorUf } from "@/componentes/config/Local";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Segmentos } from "@/componentes/ui/segmentos";
import { formatarData, hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { ErroLista, Grupo } from "@/telas/Cadastros";

const semana = new Intl.DateTimeFormat("pt-BR", { timeZone: "UTC", weekday: "short" });
const diaDaSemana = (d: string) => semana.format(new Date(`${d}T12:00:00Z`)).replace(".", "");

const OPCOES_TIPO = (Object.keys(ROTULO_TIPO_FERIADO) as TipoFeriado[]).map((valor) => ({ valor, rotulo: ROTULO_TIPO_FERIADO[valor] }));
const OPCOES_ABRANGENCIA = (Object.keys(ROTULO_ABRANGENCIA) as AbrangenciaFeriado[]).map((valor) => ({ valor, rotulo: ROTULO_ABRANGENCIA[valor] }));

function DataFeriado({ data, suave = false }: { data: string; suave?: boolean }) {
  return (
    <span className={cn("flex w-14 shrink-0 flex-col items-center rounded-xl py-1", suave ? "bg-texto/6 text-texto-suave" : "bg-primaria-fundo text-primaria")}>
      <span className="text-lg leading-tight font-semibold tabular-nums">{data.slice(8, 10)}/{data.slice(5, 7)}</span>
      <span className="text-xs">{diaDaSemana(data)}</span>
    </span>
  );
}

function mensagemFeriado(e: unknown): string | null {
  if (eErroApi(e, 409, "feriado_existente")) return "Este feriado já está cadastrado nesta data.";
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
  const [filtroTipo, setFiltroTipo] = useState<TipoFeriado | "todos">("todos");
  const [filtroAbrangencia, setFiltroAbrangencia] = useState<AbrangenciaFeriado | "todas">("todas");
  const { data: eu } = useQuery(consultaEu);
  const podeEditar = eu?.capacidades.administrar_plataforma === true;
  const [trocando, setTrocando] = useState<string | null>(null);
  const feriado = feriados.data?.find((f) => f.id === aberto) ?? null;

  const recarregar = () => {
    void qc.invalidateQueries({ queryKey: ["feriados"] });
    void qc.invalidateQueries({ queryKey: ["escala"] });
  };

  async function cadastrar(s: SugestaoFeriado) {
    setCadastrando(s.data);
    setErroSugestao(null);
    try {
      await criarFeriado({ data: s.data, nome: s.nome, abrangencia: s.abrangencia, ...(s.fonte ? { fonte: s.fonte } : {}) });
      recarregar();
      avisar(`${s.nome} cadastrado em ${formatarData(s.data)}.`);
    } catch (e) {
      setErroSugestao(mensagemFeriado(e));
    } finally {
      setCadastrando(null);
    }
  }

  /** Troca rápida na linha: Feriado ⇄ Facultativo. */
  async function trocarTipo(f: Feriado, tipo: TipoFeriado) {
    if (tipo === f.tipo) return;
    setTrocando(f.id);
    try {
      await alterarFeriado(f.id, { tipo, versao: f.versao });
      recarregar();
      avisar(tipo === "facultativo" ? `${f.nome} agora é facultativo.` : `${f.nome} agora é feriado.`);
    } catch (e) {
      avisar(mensagemFeriado(e) ?? "Não foi possível mudar o tipo.", "perigo");
    } finally {
      setTrocando(null);
    }
  }
  const visiveis = (feriados.data ?? []).filter((f) => (filtroTipo === "todos" || f.tipo === filtroTipo) && (filtroAbrangencia === "todas" || f.abrangencia === filtroAbrangencia));

  return (
    <div className="flex flex-col gap-6">
      <Cabecalho titulo="Feriados">
        <Botao tamanho="pequeno" onClick={() => setNovo(true)}>
          <Plus aria-hidden className="size-3.5" />
          Novo feriado
        </Botao>
      </Cabecalho>
      <p className="-mt-3 text-sm text-texto-suave">Feriado tira o expediente e paga o plantão; facultativo é só registro.</p>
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
        <span className="ml-auto flex flex-wrap items-center gap-2">
          <Segmentos
            rotulo="Filtrar por tipo"
            opcoes={[{ valor: "todos", rotulo: "Todos" }, ...OPCOES_TIPO]}
            valor={filtroTipo}
            aoMudar={setFiltroTipo}
          />
          <Segmentos
            rotulo="Filtrar por abrangência"
            opcoes={[{ valor: "todas", rotulo: "Todas" }, ...OPCOES_ABRANGENCIA]}
            valor={filtroAbrangencia}
            aoMudar={setFiltroAbrangencia}
          />
        </span>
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
          ) : visiveis.length === 0 ? (
            <p className="rounded-2xl bg-superficie px-4 py-3 text-sm text-texto-suave">Nenhum feriado com esse filtro.</p>
          ) : (
            <ul className="flex flex-col gap-1 rounded-2xl bg-superficie p-1.5">
              {visiveis.map((f) => {
                const facultativo = f.tipo === "facultativo";
                return (
                  <li key={f.id} className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() => setAberto(f.id)}
                      aria-label={`Editar ${f.nome}, ${formatarData(f.data)}`}
                      className="flex min-w-0 flex-1 items-center gap-3 rounded-xl px-2 py-2 text-left transition-all duration-200 ease-mola hover:bg-texto/4 active:scale-99"
                    >
                      <DataFeriado data={f.data} suave={facultativo} />
                      <span className="flex min-w-0 flex-1 flex-col">
                        <span className="flex items-center gap-2">
                          <span className={cn("truncate font-medium", facultativo && "text-texto-suave")}>{f.nome}</span>
                          {facultativo && <span className="shrink-0 rounded-md bg-texto/6 px-1.5 text-xs text-texto-suave">facultativo</span>}
                        </span>
                        <span className="truncate text-sm text-texto-fraco">
                          {[ROTULO_ABRANGENCIA[f.abrangencia], f.uf, f.fonte].filter(Boolean).join(" · ")}
                        </span>
                      </span>
                    </button>
                    <Segmentos
                      rotulo={`Tipo de ${f.nome}`}
                      opcoes={OPCOES_TIPO}
                      valor={f.tipo}
                      aoMudar={(t) => void trocarTipo(f, t)}
                      className={cn("shrink-0", (!podeEditar || trocando === f.id) && "pointer-events-none opacity-60")}
                    />
                  </li>
                );
              })}
            </ul>
          )}
        </Grupo>
      )}

      <Grupo titulo="Sugestões: nacionais de data fixa">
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
  const { data: local } = useQuery(consultaLocal);
  const [abrangencia, setAbrangencia] = useState<AbrangenciaFeriado>(feriado?.abrangencia ?? "municipal");
  const [tipo, setTipo] = useState<TipoFeriado>(feriado?.tipo ?? "feriado");
  const [fonte, setFonte] = useState(feriado?.fonte ?? "");
  // UF e município: os do feriado; num feriado novo, os da casa (Configurações › Sistema).
  const [ufEscolhida, setUf] = useState<string | null | undefined>(feriado ? (feriado.uf ?? null) : undefined);
  const [municipioEscolhido, setMunicipio] = useState<{ ibge: string | null; nome: string | null } | undefined>(feriado ? { ibge: feriado.municipio_ibge ?? null, nome: null } : undefined);
  const uf = ufEscolhida !== undefined ? ufEscolhida : (local?.uf ?? null);
  const municipio = municipioEscolhido ?? { ibge: local?.municipio_ibge ?? null, nome: local?.municipio_nome ?? null };
  const rotuloMunicipio = municipio.nome ?? (municipio.ibge && municipio.ibge === local?.municipio_ibge ? local?.municipio_nome : null) ?? municipio.ibge ?? undefined;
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
      const lugar = { uf: abrangencia === "nacional" ? "" : (uf ?? ""), municipio_ibge: abrangencia === "municipal" ? (municipio.ibge ?? "") : "" };
      // No PATCH, vazio apaga e ausente mantém; no POST só vão os campos preenchidos.
      if (feriado) await alterarFeriado(feriado.id, { data, nome: nome.trim(), abrangencia, tipo, fonte: fonte.trim(), ...lugar, versao: feriado.versao });
      else
        await criarFeriado({
          data,
          nome: nome.trim(),
          abrangencia,
          tipo,
          ...(fonte.trim() ? { fonte: fonte.trim() } : {}),
          ...(lugar.uf ? { uf: lugar.uf } : {}),
          ...(lugar.municipio_ibge ? { municipio_ibge: lugar.municipio_ibge } : {}),
        });
      aoSalvar();
      aoFechar();
      avisar(feriado ? "Feriado salvo." : `Feriado cadastrado em ${formatarData(data)}.`);
    } catch (x) {
      if (eErroApi(x, 409, "feriado_existente")) setErros({ data: "Este feriado já está cadastrado nesta data." });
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
        <span className="text-sm font-medium">Tipo</span>
        <Segmentos rotulo="Tipo" opcoes={OPCOES_TIPO} valor={tipo} aoMudar={setTipo} className="w-full" />
      </div>
      <div className="flex flex-col gap-1.5">
        <span className="text-sm font-medium">Abrangência</span>
        <Segmentos rotulo="Abrangência" opcoes={OPCOES_ABRANGENCIA} valor={abrangencia} aoMudar={setAbrangencia} className="w-full" />
      </div>
      {abrangencia !== "nacional" && (
        <div className="grid gap-3 sm:grid-cols-3">
          <div className="flex flex-col gap-1.5 sm:col-span-1">
            <span className="text-sm font-medium">UF</span>
            <SeletorUf
              valor={uf}
              aoMudar={(u) => {
                setUf(u);
                setMunicipio({ ibge: null, nome: null });
              }}
            />
          </div>
          {abrangencia === "municipal" && (
            <div className="flex flex-col gap-1.5 sm:col-span-2">
              <span className="text-sm font-medium">Município</span>
              <SeletorMunicipio uf={uf} valor={municipio.ibge} rotuloAtual={rotuloMunicipio} aoMudar={(ibge, nome) => setMunicipio({ ibge, nome })} />
            </div>
          )}
        </div>
      )}
      <Campo rotulo="Fonte (lei ou ato, opcional)" autoComplete="off" value={fonte} onChange={(e) => setFonte(e.target.value)} />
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
