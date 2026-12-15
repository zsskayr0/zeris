// Fechamento da competência (F3, fatia 3), nas telas de Benefícios do mês: barra de estado, bloqueios e pendências
// com "ciente", Aprovar, "Marcar como enviado", a faixa de deriva com o diff e as duas resoluções, e as pendências de
// compensação (também na Ficha › Pagamentos). Regras e textos vêm do servidor; a tela mostra e manda a escolha.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ArrowRight, Check, CircleCheck, Send, ShieldCheck, TriangleAlert } from "lucide-react";
import { type ReactNode, useState } from "react";
import { chavesApuracao, ROTULO_RUBRICA } from "@/api/apuracao";
import {
  aprovar,
  chavesFechamento,
  type Compensacao,
  consultaDeriva,
  dispensarCompensacao,
  type EstadoFechamento,
  type Fechamento,
  type ItemDeriva,
  lancarCompensacao,
  levar,
  marcarCiente,
  marcarEnviado,
  type Resolucao,
  retificar,
} from "@/api/fechamento";
import { type Meio, type Natureza, ROTULO_MEIO, rotuloNatureza } from "@/api/pagamentos";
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
import { SeletorCompetencia } from "@/telas/ocorrencias/Competencia";
import { rotuloCompetencia, somarCompetencia } from "@/telas/ocorrencias/entrada";
import { Valor } from "@/telas/pagamentos/pecas";
import { agruparCausas, BlocoDeCausa, type Causa } from "./Causas";

const ETAPAS: Array<{ estado: EstadoFechamento; rotulo: string }> = [
  { estado: "rascunho", rotulo: "Rascunho" },
  { estado: "aprovado", rotulo: "Aprovado" },
  { estado: "enviado", rotulo: "Enviado" },
];

function useGravar(competencia: string) {
  const qc = useQueryClient();
  /** Com a resposta do fechamento, já atualiza a tela; sempre relê o resto (compensações, deriva, apuração). */
  return (f?: Fechamento) => {
    if (f) qc.setQueryData(chavesFechamento.competencia(competencia), f);
    void qc.invalidateQueries({ queryKey: chavesFechamento.todos });
    void qc.invalidateQueries({ queryKey: chavesApuracao.todos });
  };
}

// ── Barra de estado ─────────────────────────────────────────────────────────────────────────────────────────────────

export function BarraFechamento({ f, dirige }: { f: Fechamento; dirige: boolean }) {
  const [aprovando, setAprovando] = useState(false);
  const [enviando, setEnviando] = useState(false);
  const atual = ETAPAS.findIndex((e) => e.estado === f.estado);
  const texto = (e: EstadoFechamento) =>
    e === "aprovado" && f.versao
      ? `Aprovado v${f.versao}`
      : e === "enviado" && f.enviado_data
        ? `Enviado em ${formatarData(f.enviado_data).slice(0, 5)}`
        : ETAPAS.find((x) => x.estado === e)!.rotulo;
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 rounded-3xl bg-superficie px-4 py-3 shadow-suave">
      <ol aria-label="Estado do fechamento" className="flex flex-wrap items-center gap-1.5 text-sm">
        {ETAPAS.map((e, i) => (
          <li key={e.estado} className="flex items-center gap-1.5">
            {i > 0 && <ArrowRight aria-hidden className="size-3.5 text-texto-fraco" />}
            <span
              aria-current={i === atual ? "step" : undefined}
              className={cn(
                "inline-flex items-center gap-1.5 rounded-full px-2.5 py-1 font-medium",
                i === atual ? "bg-primaria-fundo text-primaria" : i < atual ? "text-texto-suave" : "text-texto-fraco",
              )}
            >
              {i < atual && <Check aria-hidden className="size-3.5" />}
              {texto(e.estado)}
            </span>
          </li>
        ))}
      </ol>
      {dirige && f.estado === "rascunho" && (
        <Botao onClick={() => setAprovando(true)} disabled={f.bloqueios.length > 0 || f.itens === 0}>
          <ShieldCheck aria-hidden className="size-4" />
          Aprovar
        </Botao>
      )}
      {dirige && f.estado === "aprovado" && (
        <Botao variante="secundaria" onClick={() => setEnviando(true)}>
          <Send aria-hidden className="size-4" />
          Marcar como enviado
        </Botao>
      )}
      <Dialogo aberto={aprovando} aoFechar={() => setAprovando(false)} titulo={`Aprovar ${rotuloCompetencia(f.competencia)}?`} className="md:w-md">
        {aprovando && <FormAprovar f={f} aoFechar={() => setAprovando(false)} />}
      </Dialogo>
      <Dialogo aberto={enviando} aoFechar={() => setEnviando(false)} titulo="Marcar como enviado" className="md:w-md">
        {enviando && <FormEnviado f={f} aoFechar={() => setEnviando(false)} />}
      </Dialogo>
    </div>
  );
}

function FormAprovar({ f, aoFechar }: { f: Fechamento; aoFechar: () => void }) {
  const gravar = useGravar(f.competencia);
  const avisar = useAvisar();
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);
  const semCiente = f.pendencias.filter((p) => !p.ciente).length;
  async function confirmar() {
    setSalvando(true);
    setErro(null);
    try {
      gravar(await aprovar(f.competencia));
      aoFechar();
      avisar("Aprovado.");
    } catch (x) {
      gravar(); // bloqueio novo ou apuração desatualizada: a lista se atualiza por baixo do aviso
      setErro(mensagemDeErro(x) ?? "Não foi possível aprovar.");
    } finally {
      setSalvando(false);
    }
  }
  return (
    <div className="flex flex-col gap-4">
      {f.ajustados > 0 && <p className="text-info">{f.ajustados === 1 ? "1 valor ajustado" : `${f.ajustados} valores ajustados`}</p>}
      <dl className="flex flex-col divide-y divide-borda">
        <Linha rotulo="VA" valor={<Valor centavos={f.totais.va_centavos} />} />
        <Linha rotulo="VT" valor={<Valor centavos={f.totais.vt_centavos} />} />
        <Linha rotulo="Adiantamento" valor={<Valor centavos={f.totais.adiantamento_centavos} />} />
      </dl>
      {semCiente > 0 && (
        <Aviso tom="aviso">{semCiente === 1 ? "1 pendência sem ciente." : `${semCiente} pendências sem ciente.`}</Aviso>
      )}
      {erro && <Aviso tom="perigo">{erro}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao carregando={salvando} onClick={() => void confirmar()}>
          Aprovar
        </Botao>
      </div>
    </div>
  );
}

function FormEnviado({ f, aoFechar }: { f: Fechamento; aoFechar: () => void }) {
  const gravar = useGravar(f.competencia);
  const avisar = useAvisar();
  const [data, setData] = useState<string>(hoje());
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);
  async function confirmar() {
    setSalvando(true);
    setErro(null);
    try {
      gravar(await marcarEnviado(f.competencia, data));
      aoFechar();
      avisar("Marcado como enviado.");
    } catch (x) {
      setErro(mensagemDeErro(x) ?? "Não foi possível marcar.");
    } finally {
      setSalvando(false);
    }
  }
  return (
    <div className="flex flex-col gap-4">
      <CampoData rotulo="Digitado na folha em" valor={data} aoMudar={setData} autoFoco />
      {erro && <Aviso tom="perigo">{erro}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao carregando={salvando} onClick={() => void confirmar()}>
          Marcar
        </Botao>
      </div>
    </div>
  );
}

// ── Bloqueios e pendências ──────────────────────────────────────────────────────────────────────────────────────────

export function BloqueiosEPendencias({ f, dirige }: { f: Fechamento; dirige: boolean }) {
  const gravar = useGravar(f.competencia);
  const avisar = useAvisar();
  const [marcando, setMarcando] = useState<string | null>(null);
  async function marcar(chave: string, ciente: boolean) {
    setMarcando(chave);
    try {
      gravar(await marcarCiente(f.competencia, chave, ciente));
    } catch (x) {
      gravar();
      avisar(mensagemDeErro(x) ?? "Não foi possível marcar.", "perigo");
    } finally {
      setMarcando(null);
    }
  }
  // O bloqueio que o "ciente" libera também vem nas pendências: aparece só uma vez, em cima.
  const bloqueando = new Set(f.bloqueios.map((b) => b.chave));
  const pendencias = f.pendencias.filter((p) => !bloqueando.has(p.chave));
  const botaoCiente = (chave: string, nome: string, texto: string) => (
    <Botao variante="secundaria" tamanho="pequeno" carregando={marcando === chave} onClick={() => void marcar(chave, true)} aria-label={`Ciente: ${nome}, ${texto}`}>
      Ciente
    </Botao>
  );
  // D47: vínculo sem data de admissão é aviso, não bloqueia.
  const semAdmissao = f.admissao_a_confirmar;
  // D48: sem escala, o CLT fica fora dos benefícios e da folha.
  const semEscala = f.escala_a_definir ?? [];
  const totalBloqueios = new Set(f.bloqueios.map((b) => b.vinculo_id)).size;
  const dePessoas = (l: Array<{ pessoa_id: string; nome: string }>) => l.map((v) => ({ pessoa_id: v.pessoa_id, nome: v.nome, rubricas: [] as string[] }));
  const avisos = [
    semAdmissao.length > 0 && { chave: "admissao", titulo: "Admissão a confirmar", resumo: `${semAdmissao.length} ${semAdmissao.length === 1 ? "pessoa" : "pessoas"}`, pessoas: dePessoas(semAdmissao) },
    semEscala.length > 0 && { chave: "sem-escala-fora", titulo: "Sem escala, fora dos benefícios e da folha", resumo: `${semEscala.length} ${semEscala.length === 1 ? "pessoa" : "pessoas"}`, pessoas: dePessoas(semEscala) },
  ].filter((c) => !!c) as Causa[];
  if (f.bloqueios.length === 0 && pendencias.length === 0 && avisos.length === 0) return null;
  return (
    <div className="flex flex-col gap-3">
      {f.bloqueios.length > 0 && (
        <Aviso tom="perigo" titulo={totalBloqueios === 1 ? "1 bloqueio para aprovar" : `${totalBloqueios} bloqueios para aprovar`} className="gap-2.5 py-2.5">
          <div className="flex flex-col gap-2">
            {agruparCausas(f.bloqueios.filter((b) => !b.chave)).map((c) => (
              <BlocoDeCausa key={c.chave} causa={c} />
            ))}
            {f.bloqueios.filter((b) => b.chave).length > 0 && (
              <ul className="flex flex-col gap-0.5">
                {f.bloqueios
                  .filter((b) => b.chave)
                  .map((b) => (
                    <li key={`${b.vinculo_id}-${b.rubrica}`} className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
                      <span>
                        <span className="font-medium">{b.nome}</span> · {ROTULO_RUBRICA[b.rubrica]} · {b.texto}
                      </span>
                      {dirige && botaoCiente(b.chave!, b.nome, b.texto)}
                    </li>
                  ))}
              </ul>
            )}
          </div>
        </Aviso>
      )}
      {avisos.length > 0 && (
        <div className="flex flex-col gap-2 rounded-2xl bg-aviso-fundo px-4 py-2.5 text-sm">
          {avisos.map((c) => (
            <BlocoDeCausa key={c.chave} causa={c} aberto={false} />
          ))}
        </div>
      )}
      {pendencias.length > 0 && (
        <section aria-label="Pendências do fechamento" className="rounded-3xl bg-superficie px-5 py-4 shadow-suave">
          <h2 className="mb-2 text-xs font-semibold tracking-wide text-texto-fraco uppercase">Pendências</h2>
          <ul className="flex flex-col divide-y divide-borda">
            {pendencias.map((p) => (
              <li key={p.chave} className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 py-2">
                <span className={cn("min-w-0", p.ciente && "text-texto-suave")}>
                  <span className="font-medium">{p.nome}</span>
                  <span className="text-texto-fraco"> · {ROTULO_RUBRICA[p.rubrica]}</span> · {p.texto}
                </span>
                {p.ciente ? (
                  <span className="inline-flex items-center gap-1.5 text-sm text-texto-suave">
                    <CircleCheck aria-hidden className="size-4 text-sucesso" />
                    Ciente{p.ciente.autor ? ` · ${p.ciente.autor}` : ""}, {formatarData(p.ciente.em.slice(0, 10)).slice(0, 5)}
                    {dirige && (
                      <Botao variante="fantasma" tamanho="pequeno" carregando={marcando === p.chave} onClick={() => void marcar(p.chave, false)} aria-label={`Desfazer ciente: ${p.nome}, ${p.texto}`}>
                        Desfazer
                      </Botao>
                    )}
                  </span>
                ) : dirige ? (
                  botaoCiente(p.chave, p.nome, p.texto)
                ) : null}
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}

// ── Deriva ──────────────────────────────────────────────────────────────────────────────────────────────────────────

export function FaixaDeriva({ f, dirige }: { f: Fechamento; dirige: boolean }) {
  const [aberto, setAberto] = useState(false);
  // `deriva` só fala de valores; a folha do mês pode mudar sozinha.
  const soFolha = !f.deriva && f.folha_mudou.length > 0;
  if (!f.deriva && !soFolha) return null;
  const n = f.deriva?.itens ?? 0;
  return (
    <div role="status" className="flex flex-wrap items-center justify-between gap-3 rounded-2xl bg-aviso-fundo px-4 py-3">
      <p className="flex items-center gap-2.5">
        <TriangleAlert aria-hidden className="size-5 shrink-0 text-aviso" />
        <span>
          <span className="font-semibold">Mudou desde a aprovação</span> · {soFolha ? "folha do mês" : n === 1 ? "1 valor" : `${n} valores`}
        </span>
      </p>
      <Botao variante="secundaria" tamanho="pequeno" onClick={() => setAberto(true)}>
        Ver o que mudou
      </Botao>
      <Dialogo aberto={aberto} aoFechar={() => setAberto(false)} titulo="Mudou desde a aprovação" descricao={rotuloCompetencia(f.competencia)} className="md:w-2xl">
        {aberto && <DiffEResolucao f={f} dirige={dirige} aoFechar={() => setAberto(false)} />}
      </Dialogo>
    </div>
  );
}

function DiffEResolucao({ f, dirige, aoFechar }: { f: Fechamento; dirige: boolean; aoFechar: () => void }) {
  const q = useQuery(consultaDeriva(f.competencia));
  const gravar = useGravar(f.competencia);
  const avisar = useAvisar();
  const sugestao = f.deriva?.padrao ?? "retificar";
  const [marcada, setEscolha] = useState<Resolucao>(sugestao);
  // Sem diferença de valor não há o que levar: só retificar atualiza a folha do mês.
  const soFolha = !!q.data && q.data.itens.length === 0;
  const escolha: Resolucao = soFolha ? "retificar" : marcada;
  const [motivo, setMotivo] = useState("");
  const [semMotivo, setSemMotivo] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);
  const seguinte = rotuloCompetencia(somarCompetencia(f.competencia, 1));
  const rotulo = (v: Resolucao) => (v === "retificar" ? `Retificar (v${(f.versao ?? 1) + 1})` : `Levar para ${seguinte}`) + (v === sugestao ? " · sugerido" : "");
  // Item sem valor (pendente) só se resolve retificando.
  const temValor = q.data?.itens.some((i) => i.situacao !== "pendente") ?? false;

  async function resolver() {
    if (!q.data) return;
    if (escolha === "retificar" && !motivo.trim()) return setSemMotivo(true);
    setSalvando(true);
    setErro(null);
    try {
      if (escolha === "retificar") {
        const novo = await retificar(f.competencia, motivo.trim(), q.data.assinatura);
        gravar(novo);
        aoFechar();
        const n = novo.compensacoes_abertas;
        avisar(n ? `Retificado. ${n === 1 ? "1 compensação pendente." : `${n} compensações pendentes.`}` : "Retificado.");
      } else {
        const resto = await levar(f.competencia, q.data.assinatura);
        gravar();
        aoFechar();
        avisar(resto.itens.length ? `Levado para ${seguinte}. O que está pendente só se resolve retificando.` : `Vai para o ajuste de ${seguinte}.`);
      }
    } catch (x) {
      gravar(); // o diff mudou (409): relê antes de decidir de novo
      setErro(mensagemDeErro(x) ?? "Não foi possível resolver.");
    } finally {
      setSalvando(false);
    }
  }

  return (
    <div className="flex flex-col gap-4">
      {q.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(q.error)}</Aviso>
      ) : !q.data ? (
        <div className="esqueleto h-32 rounded-2xl" />
      ) : (
        <ul aria-label="O que mudou" className="flex max-h-96 flex-col divide-y divide-borda overflow-y-auto">
          {q.data.itens.map((i) => (
            <Mudanca key={`${i.vinculo_id}-${i.rubrica}`} i={i} versao={q.data.versao ?? f.versao ?? 1} />
          ))}
        </ul>
      )}
      {q.data && q.data.folha_mudou.length > 0 && (
        <p className="text-sm">
          <span className="font-semibold">Folha do mês mudou:</span> {q.data.folha_mudou.join(", ")}
        </p>
      )}
      {dirige && (
        <>
          {!soFolha && (
          <Segmentos
            rotulo="Resolução"
            opcoes={[
              { valor: "retificar", rotulo: rotulo("retificar") },
              { valor: "levar", rotulo: rotulo("levar") },
            ]}
            valor={escolha}
            aoMudar={setEscolha}
            className="w-full"
          />
          )}
          {escolha === "retificar" && (
            <Campo
              rotulo="Motivo"
              autoComplete="off"
              value={motivo}
              onChange={(e) => {
                setMotivo(e.target.value);
                setSemMotivo(false);
              }}
              erro={semMotivo ? "Informe o motivo." : undefined}
            />
          )}
          {escolha === "retificar" && f.estado === "enviado" && (
            <Aviso tom="aviso">A diferença para o que foi enviado vira pendência de compensação.</Aviso>
          )}
          {escolha === "levar" && q.data && !temValor && <Aviso tom="aviso">Sem valor para levar: só retificando.</Aviso>}
          {erro && <Aviso tom="perigo">{erro}</Aviso>}
          <div className="flex justify-end gap-2">
            <Botao variante="fantasma" onClick={aoFechar}>
              Cancelar
            </Botao>
            <Botao carregando={salvando} disabled={!q.data || (escolha === "levar" && !temValor)} onClick={() => void resolver()}>
              {escolha === "retificar" ? "Retificar" : `Levar para ${seguinte}`}
            </Botao>
          </div>
        </>
      )}
    </div>
  );
}

/** Um valor que mudou: aprovado → agora, as frases do servidor e os links para o que causou. */
function Mudanca({ i, versao }: { i: ItemDeriva; versao: number }) {
  return (
    <li className="flex flex-col gap-1 py-2.5">
      <div className="flex flex-wrap items-baseline justify-between gap-x-3">
        <span className="font-medium">
          {i.nome} <span className="font-normal text-texto-fraco">· {ROTULO_RUBRICA[i.rubrica]}</span>
        </span>
        <span className="flex items-baseline gap-1.5 whitespace-nowrap">
          <span className="text-xs text-texto-fraco">v{versao}</span>
          {i.antes_centavos == null ? "—" : <Valor centavos={i.antes_centavos} />}
          <ArrowRight aria-label="agora" className="size-3.5 self-center text-texto-fraco" />
          {i.situacao === "pendente" ? (
            <span className="text-aviso">Pendente</span>
          ) : i.depois_centavos == null ? (
            "—"
          ) : (
            <Valor centavos={i.depois_centavos} className="font-semibold" />
          )}
        </span>
      </div>
      {i.levado_centavos !== 0 && (
        <p className="text-sm text-texto-suave">
          Já levado: <Valor centavos={i.levado_centavos} />
        </p>
      )}
      {i.mudancas.length > 0 && (
        <ul className="text-sm text-texto-suave">
          {i.mudancas.map((m) => (
            <li key={m}>{m}</li>
          ))}
        </ul>
      )}
      {i.causas.length > 0 && (
        <p className="flex flex-wrap gap-x-3 text-sm">
          {i.causas.map((c) => (
            <Link
              key={c.id}
              to="/pessoas/$id"
              params={{ id: i.pessoa_id }}
              search={c.tipo === "ocorrencia" ? { aba: "ocorrencias", competencia: c.data.slice(0, 7) } : { aba: "pagamentos" }}
              className="text-primaria hover:underline"
            >
              {c.tipo === "ocorrencia" ? c.rotulo : rotuloNatureza(c.rotulo as Natureza)} · {formatarData(c.data).slice(0, 5)}
            </Link>
          ))}
        </p>
      )}
    </li>
  );
}

// ── Compensações ────────────────────────────────────────────────────────────────────────────────────────────────────

type AcaoCompensacao = { c: Compensacao; tipo: "lancar" | "dispensar" };

/** Pendências de compensação (ADR 0006): lançar numa competência futura ou dispensar com motivo. */
export function Compensacoes({ lista, dirige, comNome = true }: { lista: Compensacao[]; dirige: boolean; comNome?: boolean }) {
  const [acao, setAcao] = useState<AcaoCompensacao | null>(null);
  const abertas = lista.filter((c) => c.estado === "aberta");
  if (abertas.length === 0) return null;
  return (
    <section aria-label="Compensações pendentes" className="rounded-3xl bg-superficie px-5 py-4 shadow-suave">
      <h2 className="mb-2 text-xs font-semibold tracking-wide text-texto-fraco uppercase">Compensações pendentes</h2>
      <ul className="flex flex-col divide-y divide-borda">
        {abertas.map((c) => (
          <li key={c.id} className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 py-2">
            <span className="min-w-0">
              {comNome && <span className="font-medium">{c.nome} · </span>}
              {ROTULO_RUBRICA[c.rubrica]} de {rotuloCompetencia(c.competencia)} (v{c.versao}) · <ValorDaCompensacao c={c} />
            </span>
            {dirige && (
              <span className="flex gap-2">
                <Botao variante="secundaria" tamanho="pequeno" onClick={() => setAcao({ c, tipo: "lancar" })}>
                  Lançar em…
                </Botao>
                <Botao variante="fantasma" tamanho="pequeno" onClick={() => setAcao({ c, tipo: "dispensar" })}>
                  Dispensar
                </Botao>
              </span>
            )}
          </li>
        ))}
      </ul>
      <Dialogo
        aberto={acao !== null}
        aoFechar={() => setAcao(null)}
        titulo={acao?.tipo === "dispensar" ? "Dispensar compensação" : "Lançar compensação"}
        descricao={acao ? `${acao.c.nome} · ${ROTULO_RUBRICA[acao.c.rubrica]} de ${rotuloCompetencia(acao.c.competencia)}` : undefined}
        className="md:w-md"
      >
        {acao?.tipo === "lancar" && <FormLancarCompensacao c={acao.c} aoFechar={() => setAcao(null)} />}
        {acao?.tipo === "dispensar" && <FormDispensar c={acao.c} aoFechar={() => setAcao(null)} />}
      </Dialogo>
    </section>
  );
}

/** Meio sugerido pela rubrica (o mesmo do crédito de origem); a pessoa troca se quiser. */
const MEIO_DA_RUBRICA: Record<Compensacao["rubrica"], Meio> = { va: "flash", vt: "gvbus", adiantamento: "pix" };

function FormLancarCompensacao({ c, aoFechar }: { c: Compensacao; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  // Só numa competência posterior à retificada; sugere o mês corrente quando já é.
  const minima = somarCompetencia(c.competencia, 1);
  const corrente = hoje().slice(0, 7);
  const [competencia, setCompetencia] = useState(corrente > minima ? corrente : minima);
  const [data, setData] = useState<string>(hoje());
  const [meio, setMeio] = useState<Meio>(MEIO_DA_RUBRICA[c.rubrica]);
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);
  async function confirmar() {
    setSalvando(true);
    setErro(null);
    try {
      await lancarCompensacao(c.id, { competencia, data, meio });
      void qc.invalidateQueries({ queryKey: chavesApuracao.todos });
      void qc.invalidateQueries({ queryKey: chavesFechamento.compensacoes });
      void qc.invalidateQueries({ queryKey: ["pagamentos"] });
      aoFechar();
      avisar(`Compensação lançada em ${rotuloCompetencia(competencia)}.`);
    } catch (x) {
      setErro(mensagemDeErro(x) ?? "Não foi possível lançar.");
    } finally {
      setSalvando(false);
    }
  }
  return (
    <div className="flex flex-col gap-4">
      <dl className="flex flex-col divide-y divide-borda">
        <Linha rotulo="Aprovado antes" valor={<Valor centavos={c.anterior_centavos} />} />
        <Linha rotulo="Agora" valor={<Valor centavos={c.previsto_centavos} />} />
        <Linha rotulo={c.valor_centavos < 0 ? "A descontar" : "A pagar"} valor={<Valor centavos={Math.abs(c.valor_centavos)} className="font-semibold" />} />
      </dl>
      <div className="flex flex-col gap-1.5">
        <span className="text-sm font-medium text-texto-suave">Competência</span>
        <SeletorCompetencia competencia={competencia} aoMudar={setCompetencia} />
      </div>
      <CampoData rotulo="Data" valor={data} aoMudar={setData} />
      <Segmentos
        rotulo="Meio"
        opcoes={(["flash", "gvbus", "holerite", "pix"] as const).map((m) => ({ valor: m, rotulo: ROTULO_MEIO[m] }))}
        valor={meio}
        aoMudar={setMeio}
        className="w-full"
      />
      {erro && <Aviso tom="perigo">{erro}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao carregando={salvando} onClick={() => void confirmar()}>
          Lançar
        </Botao>
      </div>
    </div>
  );
}

function FormDispensar({ c, aoFechar }: { c: Compensacao; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [motivo, setMotivo] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);
  async function confirmar() {
    if (!motivo.trim()) return setErro("Informe o motivo.");
    setSalvando(true);
    setErro(null);
    try {
      await dispensarCompensacao(c.id, motivo.trim());
      void qc.invalidateQueries({ queryKey: chavesFechamento.compensacoes });
      aoFechar();
      avisar("Compensação dispensada.");
    } catch (x) {
      setErro(mensagemDeErro(x) ?? "Não foi possível dispensar.");
    } finally {
      setSalvando(false);
    }
  }
  return (
    <form
      noValidate
      onSubmit={(e) => {
        e.preventDefault();
        void confirmar();
      }}
      className="flex flex-col gap-4"
    >
      <p>
        <ValorDaCompensacao c={c} />
      </p>
      <Campo rotulo="Motivo" autoComplete="off" data-autofocus value={motivo} onChange={(e) => setMotivo(e.target.value)} erro={erro === "Informe o motivo." ? erro : undefined} />
      {erro && erro !== "Informe o motivo." && <Aviso tom="perigo">{erro}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao type="submit" variante="perigo" carregando={salvando}>
          Dispensar
        </Botao>
      </div>
    </form>
  );
}

function ValorDaCompensacao({ c }: { c: Compensacao }) {
  return (
    <span className="whitespace-nowrap">
      {c.valor_centavos < 0 ? "a descontar" : "a pagar"} <Valor centavos={Math.abs(c.valor_centavos)} className="font-semibold" />
    </span>
  );
}

function Linha({ rotulo, valor }: { rotulo: string; valor: ReactNode }) {
  return (
    <div className="flex items-baseline justify-between gap-3 py-1.5">
      <dt className="text-texto-suave">{rotulo}</dt>
      <dd className="tabular-nums">{valor}</dd>
    </div>
  );
}
