// "Vínculo e contrato" › adicionais (F1, fatia 2; ZERIS-FRONTEND §3.2, classe B). Uma linha por tipo, com vigência própria:
// o vigente hoje, desde quando e o agendado; "Mudar" abre o balão de vigência. Só registro: o cálculo de cada adicional
// fica para a F3 [PENDENTE], verificado com fonte apropriada. Quem não vê remuneração não vê os adicionais.
import { useQueryClient } from "@tanstack/react-query";
import { CalendarClock, Pencil } from "lucide-react";
import { type KeyboardEvent, useEffect, useRef, useState } from "react";
import { eErroApi } from "@/api/cliente";
import { type Adicional, alterarAdicional, criarAdicional, excluirAdicional, ROTULO_ADICIONAL, type TipoAdicional, type VinculoCompleto } from "@/api/ficha";
import { chavesPessoas } from "@/api/pessoas";
import { Linha } from "@/componentes/pessoas/edicao";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Balao } from "@/componentes/ui/balao";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Segmentos } from "@/componentes/ui/segmentos";
import { formatarData, formatarDataCurta, hoje, lerData, primeiroDoMes, primeiroDoProximoMes, somarDias } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";

export const TIPOS_ADICIONAL = Object.keys(ROTULO_ADICIONAL) as TipoAdicional[];

/** Exemplo de "detalhe" por tipo: texto livre, como a casa informa. */
const DICA_PARAMETROS: Record<TipoAdicional, string> = {
  insalubridade: "Ex.: o grau, como consta no laudo.",
  quinquenio: "Ex.: quantos quinquênios.",
  salario_familia: "Ex.: quantos filhos elegíveis.",
  adiantamento: "Ex.: o combinado com a pessoa.",
};

const vigenteEm = (l: Adicional[], d: string) => l.find((x) => x.inicio <= d && (x.fim == null || d < x.fim));

/** "Sim · Grau médio" ou "Não". */
export const textoAdicional = (a: Adicional | undefined) => (a ? (a.parametros ? `Sim · ${a.parametros}` : "Sim") : "Não");

export function AdicionaisDoVinculo({ pessoaId, v, podeEditar }: { pessoaId: string; v: VinculoCompleto; podeEditar: boolean }) {
  const hj = hoje();
  const ref = v.encerramento && v.encerramento < hj ? v.encerramento : hj;
  return (
    <>
      {TIPOS_ADICIONAL.map((tipo) => (
        <LinhaAdicional key={tipo} tipo={tipo} linhas={v.adicionais.filter((a) => a.tipo === tipo)} ref_={ref} pessoaId={pessoaId} vinculoId={v.id} podeEditar={podeEditar} />
      ))}
      <p className="py-2 text-xs text-texto-fraco">Adicionais: só o registro. O cálculo entra no fechamento (F3).</p>
    </>
  );
}

function LinhaAdicional({
  tipo,
  linhas,
  ref_,
  pessoaId,
  vinculoId,
  podeEditar,
}: {
  tipo: TipoAdicional;
  linhas: Adicional[];
  ref_: string;
  pessoaId: string;
  vinculoId: string;
  podeEditar: boolean;
}) {
  const [aberto, setAberto] = useState(false);
  const ancora = useRef<HTMLDivElement>(null);
  const hj = hoje();
  const rotulo = ROTULO_ADICIONAL[tipo];
  const atual = vigenteEm(linhas, ref_);
  const agendadas = linhas.filter((x) => x.inicio > hj);
  // Fim agendado do vigente: "→ Não em 01/01".
  const fimAgendado = atual?.fim && atual.fim > hj && !linhas.some((x) => x.inicio === atual.fim) ? atual.fim : null;
  return (
    <Linha rotulo={rotulo}>
      <div ref={ancora} className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
        <span className={atual ? "font-medium" : "text-texto-fraco"}>{textoAdicional(atual)}</span>
        {atual && <span className="text-sm text-texto-fraco tabular-nums">desde {formatarDataCurta(atual.inicio)}</span>}
        {[...agendadas.map((a) => ({ rotulo: textoAdicional(a), data: a.inicio })), ...(fimAgendado ? [{ rotulo: "Não", data: fimAgendado }] : [])].map((a) => (
          <span key={a.data} className="inline-flex items-center gap-1 rounded-full bg-info-fundo px-2 py-0.5 text-xs font-medium text-info">
            <CalendarClock aria-hidden className="size-3" />
            <span className="sr-only">Mudança agendada: </span>→ {a.rotulo} em {formatarDataCurta(a.data)}
          </span>
        ))}
        {podeEditar && (
          <button
            type="button"
            aria-haspopup="dialog"
            aria-expanded={aberto}
            aria-label={`Mudar ${rotulo.toLocaleLowerCase("pt-BR")}`}
            onClick={() => setAberto((a) => !a)}
            className="flex h-7 items-center gap-1.5 rounded-full bg-texto/6 px-2.5 text-xs font-semibold text-texto-suave transition-colors hover:bg-texto/10 hover:text-texto"
          >
            <Pencil aria-hidden className="size-3" />
            Mudar
          </button>
        )}
      </div>
      <Balao ancora={ancora} aberto={aberto} aoFechar={() => setAberto(false)} rotulo={`Mudar ${rotulo.toLocaleLowerCase("pt-BR")}`}>
        {aberto && <PainelAdicional tipo={tipo} linhas={linhas} atual={atual ?? null} pessoaId={pessoaId} vinculoId={vinculoId} aoFechar={() => setAberto(false)} />}
      </Balao>
    </Linha>
  );
}

/**
 * Balão de vigência do adicional. Mudança com "Tem": cria a linha a partir da data (o servidor fecha a aberta na véspera).
 * Mudança com "Não tem": encerra a vigente na data. Correção: troca o detalhe no lugar, ou apaga a linha lançada por engano.
 */
function PainelAdicional({
  tipo,
  linhas,
  atual,
  pessoaId,
  vinculoId,
  aoFechar,
}: {
  tipo: TipoAdicional;
  linhas: Adicional[];
  atual: Adicional | null;
  pessoaId: string;
  vinculoId: string;
  aoFechar: () => void;
}) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const hj = hoje();
  const rotulo = ROTULO_ADICIONAL[tipo];
  // Abre em "Tem" com o registrado: encerrar é uma escolha explícita, nunca o Enter + Enter.
  const [tem, setTem] = useState<"sim" | "nao">("sim");
  const [parametros, setParametros] = useState(atual?.parametros ?? "");
  const [observacao, setObservacao] = useState(atual?.observacao ?? "");
  const [data, setData] = useState(hj);
  const [alteracao, setAlteracao] = useState<"mudanca" | "correcao">("mudanca");
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);
  const [chave] = useState(() => crypto.randomUUID());
  // Na correção, a linha corrigida é a vigente hoje (ou a mais recente).
  const alvo = atual ?? linhas.at(-1) ?? null;

  useEffect(() => setErro(null), [tem, parametros, observacao, data, alteracao]);
  useEffect(() => {
    // Na correção, parte do que está registrado.
    if (alteracao === "correcao") {
      setTem(alvo ? "sim" : "nao");
      setParametros(alvo?.parametros ?? "");
      setObservacao(alvo?.observacao ?? "");
    }
  }, [alteracao, alvo]);

  const texto = (t: string) => t.trim() || null;
  const novo = tem === "sim" ? (texto(parametros) ? `Sim · ${parametros.trim()}` : "Sim") : "Não";

  async function salvar(dataFinal = data) {
    setSalvando(true);
    try {
      let aviso: string;
      if (alteracao === "correcao") {
        if (!alvo) throw new Error("Não há registro para corrigir. Use “É uma mudança”.");
        if (tem === "nao") {
          await excluirAdicional(alvo.id);
          aviso = `${rotulo}: registro apagado.`;
        } else {
          await alterarAdicional(alvo.id, { tipo, parametros: texto(parametros), observacao: texto(observacao), inicio: alvo.inicio, fim: alvo.fim ?? null, versao: alvo.versao });
          aviso = `${rotulo} corrigido.`;
        }
      } else if (tem === "sim") {
        if (atual && texto(parametros) === (atual.parametros ?? null) && texto(observacao) === (atual.observacao ?? null))
          throw new Error("Nada mudou. Troque o detalhe, ou escolha “Não tem” para encerrar.");
        await criarAdicional(vinculoId, { tipo, parametros: texto(parametros), observacao: texto(observacao), inicio: dataFinal }, chave);
        aviso = dataFinal > hj ? `Mudança agendada para ${formatarData(dataFinal)}.` : `${rotulo} a partir de ${formatarData(dataFinal)}.`;
      } else {
        const aberta = linhas.find((x) => x.inicio < dataFinal && (x.fim == null || dataFinal < x.fim));
        if (!aberta) throw new Error(`Não há ${rotulo.toLocaleLowerCase("pt-BR")} vigente nessa data.`);
        await alterarAdicional(aberta.id, { tipo, parametros: aberta.parametros ?? null, observacao: aberta.observacao ?? null, inicio: aberta.inicio, fim: dataFinal, versao: aberta.versao });
        aviso = `${rotulo} encerrado: o último dia foi ${formatarData(somarDias(dataFinal, -1))}.`;
      }
      await qc.invalidateQueries({ queryKey: chavesPessoas.perfil(pessoaId) });
      aoFechar();
      avisar(aviso);
    } catch (e) {
      if (eErroApi(e, 409)) void qc.invalidateQueries({ queryKey: chavesPessoas.perfil(pessoaId) });
      setErro(
        eErroApi(e, 409, "adicional_sobreposto")
          ? "Já há este adicional nesse período. Escolha outra data ou corrija o registro."
          : eErroApi(e, 409, "registro_alterado")
            ? "Alguém alterou este adicional enquanto você editava. Abra de novo."
            : mensagemDeErro(e),
      );
    } finally {
      setSalvando(false);
    }
  }

  // Enter grava (classe B: valor + Enter + Enter), salvo dentro de botões e da lista do calendário.
  function teclas(e: KeyboardEvent) {
    if (e.key !== "Enter") return;
    const el = e.target as HTMLElement;
    if (el.tagName === "BUTTON" || el.closest("[role=grid]")) return;
    e.preventDefault();
    e.stopPropagation();
    const digitada = el instanceof HTMLInputElement && el.placeholder === "dd/mm/aaaa" ? lerData(el.value) : null;
    void salvar(digitada ?? data);
  }

  return (
    <div onKeyDownCapture={teclas} className="flex w-96 max-w-full flex-col gap-3 max-md:w-full">
      <p className="font-semibold">
        {rotulo}: <span className="text-texto-suave">{textoAdicional(atual ?? undefined)}</span> → <span className="text-primaria">{novo}</span>
      </p>
      <Segmentos
        rotulo={rotulo}
        opcoes={[
          { valor: "sim", rotulo: "Tem" },
          { valor: "nao", rotulo: "Não tem" },
        ]}
        valor={tem}
        aoMudar={setTem}
        className="w-full"
      />
      {tem === "sim" && (
        <>
          <Campo rotulo="Detalhe (opcional)" dica={DICA_PARAMETROS[tipo]} autoComplete="off" data-autofocus value={parametros} onChange={(e) => setParametros(e.target.value)} />
          <Campo rotulo="Observação (opcional)" autoComplete="off" value={observacao} onChange={(e) => setObservacao(e.target.value)} />
        </>
      )}
      {alteracao === "mudanca" && (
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
      )}
      <div className="flex flex-col gap-1.5">
        <Segmentos
          rotulo="Tipo de alteração"
          opcoes={[
            { valor: "mudanca", rotulo: "É uma mudança" },
            { valor: "correcao", rotulo: "É uma correção" },
          ]}
          valor={alteracao}
          aoMudar={setAlteracao}
          className="w-full"
        />
        <p className="text-sm text-texto-suave">
          {alteracao === "correcao"
            ? tem === "nao"
              ? `Foi lançado por engano: o registro desde ${alvo ? formatarData(alvo.inicio) : "o início"} é apagado.`
              : `Estava errado desde ${alvo ? formatarData(alvo.inicio) : "o início"}: o detalhe é trocado no lugar.`
            : atual
              ? `O anterior valeu até ${formatarData(somarDias(data, -1))}.`
              : "Começa nesta data."}
        </p>
      </div>
      {alteracao === "mudanca" && data > hj && (
        <p className="flex items-center gap-2 rounded-xl bg-info-fundo px-3 py-2 text-sm text-info">
          <CalendarClock aria-hidden className="size-4 shrink-0" />
          <span className="text-texto">Fica agendada: até lá, vale o atual.</span>
        </p>
      )}
      {erro && <Aviso tom="perigo">{erro}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" tamanho="pequeno" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao tamanho="pequeno" carregando={salvando} onClick={() => void salvar()}>
          Salvar <span aria-hidden>↵</span>
        </Botao>
      </div>
    </div>
  );
}
