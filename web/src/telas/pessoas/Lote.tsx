// Seleção múltipla em Pessoas (ZERIS-FRONTEND §3.1, F1 fatia 4b): caixas na tabela, barra de ações flutuante e
// "Alterar campo…" (campo → valor → vigência → prévia em tabela → gravar → Desfazer). Só no computador.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowRight, CalendarClock, Check, CircleCheck, CircleMinus, GitMerge, Minus, PencilLine, TriangleAlert, Undo2, X } from "lucide-react";
import { type CSSProperties, type KeyboardEvent, useEffect, useId, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { eErroApi } from "@/api/cliente";
import { type AlteracaoLote, aplicarLote, desfazerLote, type ItemPrevia, previaLote, type ResultadoLote, TEXTO_AVISO } from "@/api/lote";
import { escalaDeOpcao } from "@/componentes/pessoas/edicao";
import { consultaCargos, consultaEquipes, ROTULO_ESCALA } from "@/api/pessoas";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Interruptor } from "@/componentes/ui/interruptor";
import { Segmentos } from "@/componentes/ui/segmentos";
import { type OpcaoSeletor, Seletor } from "@/componentes/ui/seletor";
import { formatarData, hoje, primeiroDoMes, primeiroDoProximoMes, somarDias } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";

// ── Seleção ──────────────────────────────────────────────────────────────────────────────────────────────────────

/** Caixa de seleção própria (nada nativo): marcada, desmarcada ou "algumas" (cabeçalho). */
export function CaixaSelecao({
  marcada,
  rotulo,
  aoMudar,
  className,
}: {
  marcada: boolean | "algumas";
  rotulo: string;
  aoMudar: (marcar: boolean, e: React.MouseEvent | KeyboardEvent) => void;
  className?: string;
}) {
  return (
    <button
      type="button"
      role="checkbox"
      aria-checked={marcada === "algumas" ? "mixed" : marcada}
      aria-label={rotulo}
      onClick={(e) => {
        e.stopPropagation();
        aoMudar(marcada !== true, e);
      }}
      className={cn("grid size-8 shrink-0 place-items-center rounded-lg outline-none transition-colors hover:bg-texto/8 focus-visible:ring-2 focus-visible:ring-foco", className)}
    >
      <span
        aria-hidden
        className={cn(
          "grid size-4.5 place-items-center rounded-md transition-all duration-150 ease-mola",
          marcada ? "bg-primaria text-sobre-primaria" : "bg-texto/12 group-hover:bg-texto/18",
        )}
      >
        {marcada === true && <Check className="size-3.5" strokeWidth={3} />}
        {marcada === "algumas" && <Minus className="size-3.5" strokeWidth={3} />}
      </span>
    </button>
  );
}

/**
 * Estado da seleção sobre as linhas visíveis. Quem sai do filtro sai da seleção (nada fica selecionado escondido).
 * Shift+clique marca o intervalo desde o último clique.
 */
export function useSelecao(visiveis: readonly string[]) {
  const [ids, setIds] = useState<ReadonlySet<string>>(new Set());
  const ultimo = useRef<string | null>(null);
  const selecionadas = useMemo(() => visiveis.filter((id) => ids.has(id)), [visiveis, ids]);

  function alternar(id: string, marcar: boolean, intervalo: boolean) {
    // O intervalo é calculado agora: o atualizador roda depois, quando `ultimo` já aponta para este clique.
    const de = ultimo.current ? visiveis.indexOf(ultimo.current) : -1;
    const ate = visiveis.indexOf(id);
    const alvo = intervalo && de >= 0 && ate >= 0 ? visiveis.slice(Math.min(de, ate), Math.max(de, ate) + 1) : [id];
    setIds((atual) => {
      const novo = new Set([...atual].filter((x) => visiveis.includes(x)));
      for (const x of alvo) {
        if (marcar) novo.add(x);
        else novo.delete(x);
      }
      return novo;
    });
    ultimo.current = id;
  }

  return {
    selecionadas,
    marcada: (id: string) => ids.has(id),
    alternar,
    todas: (marcar: boolean) => setIds(new Set(marcar ? visiveis : [])),
    limpar: () => setIds(new Set()),
    estadoCabecalho: (selecionadas.length === 0 ? false : selecionadas.length === visiveis.length ? true : "algumas") as boolean | "algumas",
  };
}

/** Barra flutuante embaixo, enquanto houver seleção. Esc limpa. */
export function BarraSelecao({
  quantas,
  total,
  aoSelecionarTodas,
  aoLimpar,
  aoAlterarCampo,
  aoMesclar,
}: {
  quantas: number;
  total: number;
  aoSelecionarTodas: () => void;
  aoLimpar: () => void;
  aoAlterarCampo: () => void;
  /** Só para quem mescla (Direção); aparece com exatamente 2 selecionadas. */
  aoMesclar?: (() => void) | undefined;
}) {
  return (
    <>
      <p aria-live="polite" className="sr-only">
        {quantas > 0 ? `${quantas} ${quantas === 1 ? "pessoa selecionada" : "pessoas selecionadas"}.` : ""}
      </p>
      {quantas > 0 &&
        // No `body`: dentro da tela, um ancestral com `transform` (animação de entrada) prenderia o `fixed` ao fim do conteúdo.
        createPortal(
          <div
            role="toolbar"
            aria-label="Ações para as pessoas selecionadas"
            onKeyDown={(e) => {
              if (e.key === "Escape") aoLimpar();
            }}
            className="anima-subir vidro-elevado fixed inset-x-0 bottom-6 z-30 mx-auto flex w-fit max-w-full items-center gap-1 rounded-full py-1.5 pr-1.5 pl-2 shadow-elevada max-md:hidden"
          >
            <button
              type="button"
              aria-label="Limpar seleção"
              onClick={aoLimpar}
              className="grid size-9 place-items-center rounded-full text-texto-suave transition-colors hover:bg-texto/8 hover:text-texto"
            >
              <X aria-hidden className="size-4.5" />
            </button>
            <span className="pr-2 pl-1 font-semibold tabular-nums">
              {quantas} {quantas === 1 ? "selecionada" : "selecionadas"}
            </span>
            {quantas < total && (
              <button
                type="button"
                onClick={aoSelecionarTodas}
                className="h-9 rounded-full px-3 text-sm font-medium text-primaria transition-colors hover:bg-primaria/10"
              >
                Selecionar todas as {total}
              </button>
            )}
            <span aria-hidden className="mx-1 h-6 w-px bg-texto/12" />
            {aoMesclar && quantas === 2 && (
              <Botao tamanho="pequeno" variante="secundaria" onClick={aoMesclar}>
                <GitMerge aria-hidden className="size-4" />
                Mesclar…
              </Botao>
            )}
            <Botao tamanho="pequeno" onClick={aoAlterarCampo}>
              <PencilLine aria-hidden className="size-4" />
              Alterar campo…
            </Botao>
          </div>,
          document.body,
        )}
    </>
  );
}

// ── Alterar campo ────────────────────────────────────────────────────────────────────────────────────────────────

/** Campos que o lote oferece hoje. Os de classe B pedem a vigência; o padrão segue o perfil (equipe: 1º do mês seguinte). */
type CampoTela = "cargo" | "escala" | "elegibilidade";
const CAMPOS: ReadonlyArray<OpcaoSeletor<CampoTela> & { vigencia: "hoje" | "proximo_mes" }> = [
  { valor: "cargo", rotulo: "Cargo", descricao: "Com vigência", vigencia: "hoje" },
  { valor: "escala", rotulo: "Plantão", descricao: "Com vigência", vigencia: "proximo_mes" },
  { valor: "elegibilidade", rotulo: "Benefícios", descricao: "VA, VT e adiantamento", vigencia: "proximo_mes" },
];

/** Cargo e equipe valem para o vínculo: quem não tem vínculo (só cadastro) não entra no lote. */
export type PessoaSelecionada = { id: string; nome: string; vinculoId: string | null };

type Etapa =
  | { nome: "editar" }
  | { nome: "previa"; alteracao: AlteracaoLote; itens: ItemPrevia[] }
  | { nome: "resultado"; resultado: ResultadoLote };

/** Diálogo do lote. A prévia não grava nada; "Gravar" aplica tudo de uma vez e o aviso oferece Desfazer. */
export function AlterarEmLote({
  aberto,
  pessoas,
  aoFechar,
  aoConcluir,
}: {
  aberto: boolean;
  pessoas: PessoaSelecionada[];
  aoFechar: () => void;
  /** Fechou depois de gravar: a tela limpa a seleção (a barra sairia por cima do aviso com Desfazer). */
  aoConcluir: () => void;
}) {
  const [etapa, setEtapa] = useState<Etapa>({ nome: "editar" });
  const avisar = useAvisar();
  const desfazer = useDesfazer();
  useEffect(() => {
    if (aberto) setEtapa({ nome: "editar" });
  }, [aberto]);
  const n = pessoas.length;

  /** Fechou depois de gravar: o aviso com Desfazer fica embaixo por 10 s (no diálogo, há o "Desfazer tudo"). */
  function fechar(desfeito = false) {
    if (etapa.nome === "resultado") aoConcluir();
    if (etapa.nome === "resultado" && !desfeito) {
      const { lote_id, gravados: g } = etapa.resultado;
      if (g > 0 && lote_id)
        avisar(`${g} ${g === 1 ? "alteração gravada" : "alterações gravadas"}.`, "sucesso", { acao: { rotulo: "Desfazer", aoClicar: () => void desfazer(lote_id) } });
    }
    aoFechar();
  }

  return (
    <Dialogo
      aberto={aberto}
      aoFechar={fechar}
      titulo={etapa.nome === "resultado" ? "Alterações gravadas" : etapa.nome === "previa" ? "Prévia das alterações" : "Alterar campo"}
      descricao={`${n} ${n === 1 ? "pessoa selecionada" : "pessoas selecionadas"}`}
      className={etapa.nome === "editar" ? "md:w-lg" : "max-w-3xl md:w-3xl"}
    >
      {etapa.nome === "editar" && <Editar pessoas={pessoas} aoCancelar={aoFechar} aoVerPrevia={(alteracao, itens) => setEtapa({ nome: "previa", alteracao, itens })} />}
      {etapa.nome === "previa" && (
        <TabelaPrevia
          alteracao={etapa.alteracao}
          itens={etapa.itens}
          aoVoltar={() => setEtapa({ nome: "editar" })}
          aoGravar={(resultado) => setEtapa({ nome: "resultado", resultado })}
        />
      )}
      {etapa.nome === "resultado" && <Resultado resultado={etapa.resultado} aoFechar={fechar} />}
    </Dialogo>
  );
}

function useOpcoesValor(campo: CampoTela): readonly OpcaoSeletor<string>[] {
  const { data: cargos } = useQuery(consultaCargos);
  const { data: equipes } = useQuery(consultaEquipes);
  if (campo === "cargo") return (cargos ?? []).filter((c) => c.ativo).map((c) => ({ valor: c.id, rotulo: c.nome }));
  return [
    ...(equipes ?? [])
      .filter((e) => e.ativa)
      .map((e) => ({ valor: `equipe:${e.id}`, rotulo: e.codigo, descricao: `12x36 · ${e.turno === "N" ? "noturno" : "diurno"}` })),
    { valor: "expediente_5x2:", rotulo: "Sem plantão", descricao: ROTULO_ESCALA.expediente_5x2 },
    { valor: "jornada_programada:", rotulo: ROTULO_ESCALA.jornada_programada, descricao: "Dias e horários combinados" },
  ];
}

function Nomes({ pessoas }: { pessoas: PessoaSelecionada[] }) {
  const [todas, setTodas] = useState(false);
  const MAX = 6;
  const visiveis = todas ? pessoas : pessoas.slice(0, MAX);
  return (
    <ul aria-label="Pessoas selecionadas" className="flex flex-wrap gap-1.5">
      {visiveis.map((p) => (
        <li key={p.id} className="rounded-full bg-texto/6 px-2.5 py-1 text-sm">
          {p.nome}
        </li>
      ))}
      {pessoas.length > MAX && (
        <li>
          <button
            type="button"
            onClick={() => setTodas((t) => !t)}
            className="rounded-full px-2.5 py-1 text-sm font-medium text-primaria transition-colors hover:bg-primaria/10"
          >
            {todas ? "Mostrar menos" : `+${pessoas.length - MAX}`}
          </button>
        </li>
      )}
    </ul>
  );
}

function Editar({
  pessoas,
  aoCancelar,
  aoVerPrevia,
}: {
  pessoas: PessoaSelecionada[];
  aoCancelar: () => void;
  aoVerPrevia: (alteracao: AlteracaoLote, itens: ItemPrevia[]) => void;
}) {
  const hj = hoje();
  const [campo, setCampo] = useState<CampoTela>("cargo");
  const semVinculo = pessoas.filter((p) => !p.vinculoId);
  const def = CAMPOS.find((c) => c.valor === campo)!;
  const opcoes = useOpcoesValor(campo);
  const [valor, setValor] = useState("");
  const [eleg, setEleg] = useState({ va: false, vt: false, adiantamento: false });
  const [passagens, setPassagens] = useState("2");
  const [data, setData] = useState(hj);
  const [tipo, setTipo] = useState<"mudanca" | "correcao">("mudanca");
  const [motivo, setMotivo] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [carregando, setCarregando] = useState(false);
  const idForm = useId();

  // Trocar o campo recomeça o valor e põe a data padrão dele.
  useEffect(() => {
    setValor("");
    setData(def.vigencia === "hoje" ? hj : primeiroDoProximoMes(hj));
  }, [campo, def.vigencia, hj]);
  useEffect(() => setErro(null), [campo, valor, eleg, passagens, data, tipo, motivo]);
  const nPassagens = Number(passagens);

  async function verPrevia() {
    if (campo === "elegibilidade") {
      if (eleg.vt && !(Number.isInteger(nPassagens) && nPassagens >= 1)) return setErro("Informe as passagens por dia.");
    } else if (!valor) return setErro(`Escolha ${campo === "cargo" ? "o novo cargo" : "o novo plantão"}.`);
    const alvos = pessoas.flatMap((p) => (p.vinculoId ? [p.vinculoId] : []));
    if (alvos.length === 0) return setErro("Ninguém selecionado tem vínculo.");
    const vigencia = { a_partir_de: data, tipo, motivo: motivo.trim() || null };
    const alteracao: AlteracaoLote =
      campo === "cargo"
        ? { campo: "cargo", cargo_id: valor, vigencia }
        : campo === "elegibilidade"
          ? { campo: "elegibilidade", valor: { ...eleg, vt_passagens_dia: eleg.vt ? nPassagens : null }, vigencia }
          : { campo: "escala", valor: escalaDeOpcao(valor), vigencia };
    setCarregando(true);
    try {
      const { itens } = await previaLote(alteracao, alvos);
      aoVerPrevia(alteracao, itens);
    } catch (e) {
      setErro(mensagemDeErro(e));
    } finally {
      setCarregando(false);
    }
  }

  return (
    <form
      id={idForm}
      noValidate
      onSubmit={(e) => {
        e.preventDefault();
        void verPrevia();
      }}
      className="flex flex-col gap-5"
    >
      <Nomes pessoas={pessoas} />
      {semVinculo.length > 0 && (
        <Aviso tom="aviso">
          {juntar(semVinculo.map((p) => p.nome))} {semVinculo.length === 1 ? "não tem vínculo e fica" : "não têm vínculo e ficam"} de fora.
        </Aviso>
      )}
      <div className="grid gap-3 sm:grid-cols-2">
        <div className="flex flex-col gap-1.5">
          <span aria-hidden className="text-sm font-medium text-texto-suave">
            Campo
          </span>
          <Seletor rotulo="Campo" opcoes={CAMPOS} valor={campo} aoMudar={setCampo} />
        </div>
        {campo !== "elegibilidade" && (
          <div className="flex flex-col gap-1.5">
            <span aria-hidden className="text-sm font-medium text-texto-suave">
              {campo === "cargo" ? "Novo cargo" : "Novo plantão"}
            </span>
            <Seletor
              rotulo={campo === "cargo" ? "Novo cargo" : "Novo plantão"}
              opcoes={[{ valor: "", rotulo: "Escolher…" }, ...opcoes]}
              valor={valor}
              aoMudar={setValor}
            />
          </div>
        )}
      </div>
      {campo === "elegibilidade" && (
        <fieldset className="flex flex-col gap-2">
          <legend className="sr-only">Passam a receber</legend>
          {(
            [
              ["va", "VA"],
              ["vt", "VT"],
              ["adiantamento", "Adiantamento"],
            ] as const
          ).map(([k, rotulo]) => (
            <div key={k} className="flex items-center justify-between gap-3">
              <span aria-hidden className="font-medium">
                {rotulo}
              </span>
              <Interruptor rotulo={rotulo} ligado={eleg[k]} aoMudar={(l) => setEleg((e) => ({ ...e, [k]: l }))} />
            </div>
          ))}
          {eleg.vt && <Campo rotulo="Passagens por dia" inputMode="numeric" autoComplete="off" value={passagens} onChange={(e) => setPassagens(e.target.value.replace(/\D/g, ""))} />}
        </fieldset>
      )}
      <fieldset className="flex flex-col gap-3 rounded-2xl bg-texto/4 p-4">
        <legend className="sr-only">Vigência</legend>
        <CampoData
          rotulo="A partir de"
          valor={data}
          aoMudar={setData}
          atalhos={[
            { rotulo: "Hoje", data: hj },
            { rotulo: "1º do mês", data: primeiroDoMes(hj) },
            { rotulo: "1º do próximo mês", data: primeiroDoProximoMes(hj) },
          ]}
        />
        <div className="flex flex-col gap-1.5">
          <Segmentos
            rotulo="Tipo de alteração"
            opcoes={[
              { valor: "mudanca", rotulo: "É uma mudança" },
              { valor: "correcao", rotulo: "É uma correção" },
            ]}
            valor={tipo}
            aoMudar={setTipo}
            className="w-full"
          />
          <p className="text-sm text-texto-suave">
            {tipo === "mudanca"
              ? `Para cada pessoa, o valor anterior vale até ${formatarData(somarDias(data, -1))}.`
              : "Estava errado: o valor de cada pessoa é trocado no lugar, sem nova vigência."}
          </p>
        </div>
        {tipo === "mudanca" && data > hj && (
          <p className="flex items-center gap-2 rounded-xl bg-info-fundo px-3 py-2 text-sm text-info">
            <CalendarClock aria-hidden className="size-4 shrink-0" />
            <span className="text-texto">Fica agendada: até lá, vale o atual.</span>
          </p>
        )}
        <Campo rotulo="Motivo (opcional)" value={motivo} autoComplete="off" onChange={(e) => setMotivo(e.target.value)} />
      </fieldset>
      {erro && <Aviso tom="perigo">{erro}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoCancelar}>
          Cancelar
        </Botao>
        <Botao type="submit" form={idForm} carregando={carregando}>
          Ver prévia
          <ArrowRight aria-hidden className="size-4" />
        </Botao>
      </div>
    </form>
  );
}

const ROTULO_CAMPO: Record<CampoTela, string> = { cargo: "cargo", escala: "plantão", elegibilidade: "benefícios" };

/** O item fica de fora quando o servidor já diz que não dá para gravar (`erro`). */
const foraDoLote = (i: ItemPrevia) => !!i.erro;
const grava = (i: ItemPrevia) => i.muda && !i.erro;

/** Status de cada item: sempre ícone + texto (nunca só cor). */
function StatusItem({ item }: { item: ItemPrevia }) {
  if (foraDoLote(item))
    return (
      <span className="inline-flex items-center gap-1.5 font-medium text-aviso">
        <TriangleAlert aria-hidden className="size-4" />
        Fica de fora
      </span>
    );
  if (item.muda && item.avisos.length === 0)
    return (
      <span className="inline-flex items-center gap-1.5 font-medium text-primaria">
        <CircleCheck aria-hidden className="size-4" />
        Muda
      </span>
    );
  if (item.muda)
    return (
      <span className="inline-flex items-center gap-1.5 font-medium text-aviso">
        <TriangleAlert aria-hidden className="size-4" />
        Muda, com aviso
      </span>
    );
  return (
    <span className="inline-flex items-center gap-1.5 text-texto-fraco">
      <CircleMinus aria-hidden className="size-4" />
      Já está assim
    </span>
  );
}

const vigenciaDe = (a: AlteracaoLote) => ("vigencia" in a ? a.vigencia : null);

function TabelaPrevia({
  alteracao,
  itens,
  aoVoltar,
  aoGravar,
}: {
  alteracao: AlteracaoLote;
  itens: ItemPrevia[];
  aoVoltar: () => void;
  aoGravar: (r: ResultadoLote) => void;
}) {
  const qc = useQueryClient();
  const [erro, setErro] = useState<string | null>(null);
  const [gravando, setGravando] = useState(false);
  const chave = useRef(crypto.randomUUID());
  const mudam = itens.filter(grava).length;
  const iguais = itens.filter((i) => !i.muda && !i.erro).length;
  const fora = itens.filter(foraDoLote).length;
  const comAviso = itens.filter((i) => grava(i) && i.avisos.length > 0).length;
  const v = vigenciaDe(alteracao);
  // O que muda primeiro, depois os avisos, depois o que fica de fora e o que já está assim.
  const ordenados = [...itens].sort((a, b) => rank(a) - rank(b) || (a.nome ?? "").localeCompare(b.nome ?? "", "pt-BR"));

  async function gravar() {
    setGravando(true);
    setErro(null);
    try {
      const r = await aplicarLote(
        alteracao,
        itens.filter(grava).map((i) => ({ id: i.id, versao: i.versao })),
        chave.current,
      );
      void qc.invalidateQueries({ queryKey: ["pessoas"] });
      aoGravar(r);
    } catch (e) {
      setErro(mensagemDeErro(e));
    } finally {
      setGravando(false);
    }
  }

  return (
    <div className="flex flex-col gap-4">
      <p className="text-texto-suave">
        <strong className="font-semibold text-texto">
          {v?.tipo === "correcao" ? "Correção" : "Mudança"} de {ROTULO_CAMPO[alteracao.campo as CampoTela] ?? alteracao.campo}
        </strong>
        {v?.tipo === "mudanca" && (
          <>
            {v.a_partir_de > hoje() ? " agendada para " : " a partir de "}
            <span className="tabular-nums">{formatarData(v.a_partir_de)}</span>
          </>
        )}
        . Nada foi gravado ainda.
      </p>
      <ul aria-label="Resumo" className="flex flex-wrap gap-2 text-sm">
        <li className="rounded-full bg-primaria-fundo px-3 py-1 font-medium text-primaria tabular-nums">
          {mudam} {mudam === 1 ? "muda" : "mudam"}
        </li>
        {iguais > 0 && <li className="rounded-full bg-texto/6 px-3 py-1 text-texto-suave tabular-nums">{iguais} já {iguais === 1 ? "está" : "estão"} assim</li>}
        {fora > 0 && (
          <li className="rounded-full bg-aviso-fundo px-3 py-1 font-medium text-aviso tabular-nums">
            {fora} {fora === 1 ? "fica" : "ficam"} de fora
          </li>
        )}
        {comAviso > 0 && (
          <li className="rounded-full bg-aviso-fundo px-3 py-1 font-medium text-aviso tabular-nums">
            {comAviso} {comAviso === 1 ? "aviso" : "avisos"}
          </li>
        )}
      </ul>
      <div className="max-h-96 overflow-y-auto rounded-2xl bg-texto/4 p-1">
        <table aria-label="Prévia" className="w-full border-separate border-spacing-0 text-sm">
          <thead>
            <tr className="text-left text-xs font-semibold tracking-wide text-texto-fraco uppercase">
              <th scope="col" className="px-3 py-2">
                Pessoa
              </th>
              <th scope="col" className="px-3 py-2">
                Antes
              </th>
              <th scope="col" className="px-3 py-2">
                <span className="sr-only">para</span>
              </th>
              <th scope="col" className="px-3 py-2">
                Depois
              </th>
              <th scope="col" className="px-3 py-2">
                Situação
              </th>
            </tr>
          </thead>
          <tbody>
            {ordenados.map((i, n) => (
              <tr key={i.id} className="anima-item" style={{ "--i": n } as CSSProperties}>
                <td className="rounded-l-xl px-3 py-2.5 align-top font-medium">
                  {i.nome ?? "—"}
                  {i.matricula != null && <span className="ml-1.5 font-normal text-texto-fraco tabular-nums">#{i.matricula}</span>}
                </td>
                <td className={cn("px-3 py-2.5 align-top whitespace-nowrap", grava(i) ? "text-texto-suave" : "text-texto-fraco")}>{i.atual ?? "—"}</td>
                <td aria-hidden className="py-2.5 align-top text-texto-fraco">
                  <ArrowRight className="size-4" />
                </td>
                <td className={cn("px-3 py-2.5 align-top whitespace-nowrap", grava(i) ? "font-medium text-texto" : "text-texto-fraco")}>
                  {grava(i) ? (i.novo ?? "—") : "sem mudança"}
                </td>
                <td className="rounded-r-xl px-3 py-2.5 align-top">
                  <span className="flex flex-col gap-0.5">
                    <StatusItem item={i} />
                    {i.erro && <span className="text-xs text-texto-suave">{i.erro}</span>}
                    {i.avisos.map((a) => (
                      <span key={a} className="text-xs text-texto-suave">
                        {TEXTO_AVISO[a]}
                      </span>
                    ))}
                  </span>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      {erro && <Aviso tom="perigo">{erro}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoVoltar}>
          Voltar
        </Botao>
        <Botao onClick={() => void gravar()} carregando={gravando} disabled={mudam === 0}>
          {mudam === 0 ? "Nada para gravar" : `Gravar ${mudam} ${mudam === 1 ? "alteração" : "alterações"}`}
        </Botao>
      </div>
    </div>
  );
}

/** Desfazer o lote (D17): o servidor recusa (409) se algum item foi editado depois, e diz quais na mensagem. */
function useDesfazer() {
  const qc = useQueryClient();
  const avisar = useAvisar();
  return async (loteId: string): Promise<boolean> => {
    try {
      await desfazerLote(loteId);
      void qc.invalidateQueries({ queryKey: ["pessoas"] });
      avisar("Lote desfeito.", "sucesso");
      return true;
    } catch (e) {
      const m = mensagemDeErro(e) ?? "Não foi possível desfazer.";
      avisar(eErroApi(e, 409) ? maiuscula(m) : m, "perigo");
      return false;
    }
  };
}

const maiuscula = (t: string) => t.charAt(0).toLocaleUpperCase("pt-BR") + t.slice(1);
const rank = (i: ItemPrevia) => (grava(i) && !i.avisos.length ? 0 : grava(i) ? 1 : i.erro ? 2 : 3);

function juntar(nomes: string[]) {
  return nomes.length <= 1 ? (nomes[0] ?? "") : `${nomes.slice(0, -1).join(", ")} e ${nomes.at(-1)}`;
}

/** Resultado por item, anunciado pelo leitor de tela. Conflito = mudou desde a prévia; inválido = o servidor recusou. */
function Resultado({ resultado, aoFechar }: { resultado: ResultadoLote; aoFechar: (desfeito?: boolean) => void }) {
  const pulados = resultado.itens.filter((i) => i.situacao === "conflito" || i.situacao === "invalido");
  const iguais = resultado.itens.filter((i) => i.situacao === "sem_mudanca");
  const desfazer = useDesfazer();
  const [desfazendo, setDesfazendo] = useState(false);
  const g = resultado.gravados;
  return (
    <div className="flex flex-col gap-4">
      <div aria-live="polite" className="flex flex-col gap-3">
        <p className="flex items-center gap-2 font-medium">
          <CircleCheck aria-hidden className="size-5 text-sucesso" />
          {g} {g === 1 ? "alteração gravada" : "alterações gravadas"}
          {iguais.length > 0 && <span className="font-normal text-texto-suave">· {iguais.length} sem mudança</span>}
        </p>
        {pulados.length > 0 && (
          <div className="flex flex-col gap-2 rounded-2xl bg-aviso-fundo p-4">
            <p className="flex items-center gap-2 font-medium text-texto">
              <TriangleAlert aria-hidden className="size-4.5 text-aviso" />
              {pulados.length} {pulados.length === 1 ? "ficou de fora" : "ficaram de fora"}
            </p>
            <ul className="flex flex-col gap-1 text-sm">
              {pulados.map((i) => (
                <li key={i.id}>
                  <span className="font-medium">{i.nome ?? "—"}</span>
                  <span className="text-texto-suave">
                    : {i.situacao === "conflito" ? "mudou desde a prévia" : (i.mensagem ?? "recusado")}
                    {i.situacao === "conflito" && i.atual ? ` (agora: ${i.atual})` : ""}
                  </span>
                </li>
              ))}
            </ul>
          </div>
        )}
      </div>
      <div className="flex justify-end gap-2">
        {g > 0 && resultado.lote_id && (
          <Botao
            variante="secundaria"
            carregando={desfazendo}
            onClick={async () => {
              setDesfazendo(true);
              const ok = await desfazer(resultado.lote_id!);
              setDesfazendo(false);
              if (ok) aoFechar(true);
            }}
          >
            <Undo2 aria-hidden className="size-4" />
            Desfazer tudo
          </Botao>
        )}
        <Botao onClick={() => aoFechar()}>Concluir</Botao>
      </div>
    </div>
  );
}
