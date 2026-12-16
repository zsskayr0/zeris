// As três classes de campo do perfil (ZERIS-FRONTEND §3.2):
// A — simples (clicar, digitar, Enter; "Salvo · Desfazer"; conflito por campo);
// B — com vigência (balão: novo valor, a partir de, mudança/correção, motivo quando obrigatório);
// C — calculado (só leitura, `ƒ` com balão que explica a conta).
import { useQueryClient } from "@tanstack/react-query";
import { CalendarClock, Pencil, TriangleAlert } from "lucide-react";
import { createContext, type KeyboardEvent, type ReactNode, useContext, useEffect, useRef, useState } from "react";
import { type ErroApi, eErroApi } from "@/api/cliente";
import {
  alterarCampo,
  type CampoPessoa,
  type CampoVigencia as SerieVigencia,
  chavesPessoas,
  type Conflito,
  mudarVigencia,
  type PessoaPerfil,
  type TipoEscala,
  type Turno,
  type ValorEscala,
} from "@/api/pessoas";
import { alterarCampoFicha, type CampoFicha, type CampoVinculo, mudarDepartamento, type ValorCampo } from "@/api/ficha";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Balao } from "@/componentes/ui/balao";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dica } from "@/componentes/ui/dica";
import { Segmentos } from "@/componentes/ui/segmentos";
import { type OpcaoSeletor, Seletor } from "@/componentes/ui/seletor";
import { formatarData, formatarDataCurta, hoje, lerData, primeiroDoMes, primeiroDoProximoMes, somarDias } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { formatarQuando } from "@/lib/formato";
import { cn } from "@/lib/utils";

/** Linha rótulo/valor das listas do perfil. */
export function Linha({ rotulo, children, className }: { rotulo: string; children: ReactNode; className?: string }) {
  return (
    <div className={cn("flex min-h-11 flex-col gap-0.5 py-2 sm:flex-row sm:items-center sm:gap-4", className)}>
      <dt className="shrink-0 text-sm text-texto-suave sm:w-40">{rotulo}</dt>
      <dd className="min-w-0 flex-1">{children}</dd>
    </div>
  );
}

/** Campos classe A que o perfil devolve em texto (o CPF e o bancário têm fluxo próprio). */
export type CampoA = Extract<CampoPessoa, keyof PessoaPerfil>;

const quando = (iso: string) => {
  const q = formatarQuando(iso);
  return q.includes(" às ") ? `em ${q}` : `às ${q}`;
};

/** Texto do campo → valor do PATCH: "Sim"/"Não" vão como `true`/`false`. */
export function valorDoTexto(tipo: string, v: string | null): ValorCampo | null {
  return tipo === "simnao" && v != null ? v === "true" : v;
}

/** Classe A: clicar → digitar → Enter. Esc cancela. Grava com a versão lida; 409 vira o aviso de conflito. */
export function CampoSimples({
  pessoa,
  campo,
  rotulo,
  podeEditar,
  tipo = "texto",
  vazio = "Adicionar",
  rotuloVazio,
  aoGravar,
  aoBuscar,
  rotuloAtual,
  formatar: formatarDado,
  valor: valorDado,
  opcoes,
  versao: versaoDada,
  salvar,
  inputMode,
}: {
  pessoa: PessoaPerfil;
  /** Campo do PATCH de pessoa (ou do vínculo, com `salvar`). */
  campo: CampoPessoa | CampoFicha | CampoVinculo;
  rotulo: string;
  podeEditar: boolean;
  /** `lista`: seletor próprio (com busca quando há muitas opções); `simnao`: Sim, Não ou Não informado. */
  tipo?: "texto" | "data" | "telefone" | "email" | "lista" | "simnao";
  vazio?: string;
  /** Lista: o rótulo da opção vazia (padrão "Não informado"), também mostrado a quem só lê; ex.: um valor derivado. */
  rotuloVazio?: string;
  /** Depois de gravar (com a versão nova), por exemplo para completar o endereço pelo CEP. */
  aoGravar?: (valor: string | null, versao: number) => void;
  /** Lista com busca no servidor (ver `Seletor`). */
  aoBuscar?: (termo: string) => void;
  rotuloAtual?: string;
  formatar?: (v: string) => ReactNode;
  /** Valor em texto quando o campo não está no topo do perfil (ficha, vínculo). */
  valor?: string | null;
  opcoes?: readonly OpcaoSeletor<string>[];
  /** Versão lida e gravação próprias (campos do vínculo); sem elas, o PATCH de pessoa com `pessoa.versao`. */
  versao?: number;
  salvar?: (valor: string | null, versao: number) => Promise<{ versao: number }>;
  inputMode?: "numeric" | "text";
}) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const noTopo = valorDado === undefined;
  const valor = noTopo ? ((pessoa as unknown as Record<string, string | null | undefined>)[campo] ?? null) : valorDado;
  const versaoLida = versaoDada ?? pessoa.versao;
  const gravarNoServidor =
    salvar ??
    ((v: string | null, versao: number) =>
      noTopo ? alterarCampo(pessoa.id, campo as CampoPessoa, v, versao) : alterarCampoFicha(pessoa.id, campo as CampoFicha, valorDoTexto(tipo, v), versao));
  const formatar =
    formatarDado ??
    ((v: string): ReactNode =>
      tipo === "simnao" ? (v === "true" ? "Sim" : "Não") : tipo === "lista" ? (opcoes?.find((o) => o.valor === v)?.rotulo ?? v) : v);
  const [editando, setEditando] = useState(false);
  const [texto, setTexto] = useState(valor ?? "");
  const [salvando, setSalvando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const [conflito, setConflito] = useState<(Conflito & { meu: string | null }) | null>(null);
  // O blur do campo (ao clicar fora, ou ao desabilitar) não pode disparar uma segunda gravação.
  const ocupado = useRef(false);
  // O que acabou de ser gravado nesta edição: o blur que chega depois (o campo ainda montado, o perfil ainda não
  // relido) não grava de novo o mesmo valor.
  const gravado = useRef<{ valor: string | null } | null>(null);
  const botao = useRef<HTMLButtonElement>(null);
  const chave = chavesPessoas.perfil(pessoa.id);

  // No topo do perfil, aplica já no cache; nos demais (ficha, vínculo), relê o perfil.
  const aplicar = (v: string | null, versao: number) => {
    if (noTopo) qc.setQueryData<PessoaPerfil>(chave, (a) => (a ? { ...a, [campo]: v, versao } : a));
  };

  const atualizarTudo = () => {
    void qc.invalidateQueries({ queryKey: chave });
    void qc.invalidateQueries({ queryKey: ["pessoas", "lista"] });
  };

  async function gravar(novo: string | null, versao: number, anterior: string | null) {
    if (ocupado.current) return;
    ocupado.current = true;
    setSalvando(true);
    setErro(null);
    try {
      const r = await gravarNoServidor(novo, versao);
      gravado.current = { valor: novo };
      aplicar(novo, r.versao);
      atualizarTudo();
      aoGravar?.(novo, r.versao);
      setEditando(false);
      setConflito(null);
      botao.current?.focus();
      avisar("Salvo.", "sucesso", {
        acao: {
          rotulo: "Desfazer",
          aoClicar: () => {
            const v = salvar ? r.versao : (qc.getQueryData<PessoaPerfil>(chave)?.versao ?? r.versao);
            gravarNoServidor(anterior, v)
              .then((d) => {
                aplicar(anterior, d.versao);
                atualizarTudo();
                avisar("Desfeito.", "info");
              })
              .catch((e: unknown) => avisar(mensagemDeErro(e) ?? "Não foi possível desfazer.", "perigo"));
          },
        },
      });
    } catch (e) {
      const c = eErroApi(e, 409, "conflito_campo") ? ((e as ErroApi).corpo as Conflito) : null;
      if (c) {
        setConflito({ ...c, meu: novo });
        setEditando(false);
      } else setErro(mensagemDeErro(e));
    } finally {
      ocupado.current = false;
      setSalvando(false);
    }
  }

  function confirmar(bruto: string) {
    if (ocupado.current) return;
    const novo = bruto.trim() === "" ? null : bruto.trim();
    if (novo === valor || (gravado.current && gravado.current.valor === novo)) {
      setEditando(false);
      return;
    }
    void gravar(novo, versaoLida, valor);
  }

  function teclas(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      setEditando(false);
      setErro(null);
      requestAnimationFrame(() => botao.current?.focus());
    }
  }

  if (!podeEditar) {
    return (
      <Linha rotulo={rotulo}>
        <span className={valor ? undefined : "text-texto-fraco"}>{valor ? formatar(valor) : (rotuloVazio ?? "—")}</span>
      </Linha>
    );
  }

  const avisoConflito = conflito && (
    <div role="alert" className="anima-subir mt-2 flex flex-col gap-2 rounded-xl bg-aviso-fundo p-3">
      <p className="flex gap-2 text-sm">
        <TriangleAlert aria-hidden className="mt-0.5 size-4 shrink-0 text-aviso" />
        <span>
          Este campo foi alterado por <strong className="font-semibold">{conflito.alterado_por ?? "outra pessoa"}</strong>
          {conflito.alterado_em ? ` ${quando(conflito.alterado_em)}` : ""} (agora:{" "}
          <strong className="font-semibold">{conflito.valor_atual ?? "vazio"}</strong>
          ).
        </span>
      </p>
      <div className="flex flex-wrap gap-2">
        <Botao
          variante="secundaria"
          tamanho="pequeno"
          onClick={() => {
            // O valor do conflito vem pronto para ler (data formatada, mascarado): relê o perfil em vez de usá-lo.
            atualizarTudo();
            setConflito(null);
            setEditando(false);
          }}
        >
          Usar o valor atual
        </Botao>
        <Botao tamanho="pequeno" carregando={salvando} onClick={() => void gravar(conflito.meu, conflito.versao, conflito.valor_atual ?? null)}>
          Gravar o meu
        </Botao>
      </div>
    </div>
  );

  // Lista e sim/não gravam na escolha, sem modo de edição.
  if (tipo === "lista" || tipo === "simnao") {
    return (
      <Linha rotulo={rotulo}>
        {tipo === "lista" ? (
          <Seletor
            rotulo={rotulo}
            opcoes={[{ valor: "", rotulo: rotuloVazio ?? "Não informado" }, ...(opcoes ?? [])]}
            valor={valor ?? ""}
            aoBuscar={aoBuscar}
            rotuloAtual={rotuloAtual}
            aoMudar={(v) => (v || null) !== valor && void gravar(v || null, versaoLida, valor)}
            className={cn("-ml-2 h-9 max-w-80 bg-transparent px-2 hover:bg-texto/6", !valor && "text-texto-fraco")}
          />
        ) : (
          <Segmentos
            rotulo={rotulo}
            opcoes={[
              { valor: "true", rotulo: "Sim" },
              { valor: "false", rotulo: "Não" },
              { valor: "", rotulo: "Não informado" },
            ]}
            valor={valor ?? ""}
            aoMudar={(v) => void gravar(v || null, versaoLida, valor)}
          />
        )}
        {erro && (
          <p role="alert" className="mt-1 text-sm text-perigo">
            {erro}
          </p>
        )}
        {avisoConflito}
      </Linha>
    );
  }

  return (
    <Linha rotulo={rotulo}>
      {editando ? (
        <div onKeyDown={teclas} className="flex flex-col gap-1.5">
          {tipo === "data" ? (
            <CampoData rotulo={rotulo} ocultarRotulo autoFoco valor={valor} aoMudar={(d) => void gravar(d, versaoLida, valor)} />
          ) : (
            <input
              autoFocus
              aria-label={rotulo}
              type={tipo === "email" ? "email" : "text"}
              inputMode={tipo === "telefone" ? "tel" : tipo === "email" ? "email" : inputMode}
              value={texto}
              disabled={salvando}
              onChange={(e) => setTexto(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") confirmar(texto);
              }}
              onBlur={() => confirmar(texto)}
              className="h-10 w-full rounded-xl bg-texto/6 px-3 ring-1 ring-foco outline-none"
            />
          )}
        </div>
      ) : (
        <button
          ref={botao}
          type="button"
          onClick={() => {
            setTexto(valor ?? "");
            gravado.current = null;
            setEditando(true);
            setConflito(null);
          }}
          aria-label={`${rotulo}: ${valor ?? "vazio"}. Editar`}
          className="group -mx-2 flex min-h-9 w-full max-w-full items-center gap-2 rounded-lg px-2 text-left transition-colors hover:bg-texto/6"
        >
          <span className={cn("min-w-0 truncate", !valor && "text-texto-fraco")}>{valor ? formatar(valor) : vazio}</span>
          <Pencil
            aria-hidden
            className="size-3.5 shrink-0 text-texto-fraco opacity-0 transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100"
          />
        </button>
      )}
      {erro && (
        <p role="alert" className="mt-1 text-sm text-perigo">
          {erro}
        </p>
      )}
      {avisoConflito}
    </Linha>
  );
}

/** Classe C: calculado, só leitura; o `ƒ` explica a conta num balão (hover e foco). */
export function Calculado({ rotulo, valor, explicacao }: { rotulo: string; valor: ReactNode; explicacao: string }) {
  return (
    <Linha rotulo={rotulo}>
      <span className="flex items-center gap-2">
        <span>{valor}</span>
        <Dica texto={explicacao} lado="acima">
          <span
            tabIndex={0}
            role="img"
            aria-label={`${rotulo}: calculado`}
            className="grid size-5 cursor-help place-items-center rounded-md bg-texto/8 font-mono text-xs text-texto-suave italic outline-none focus-visible:ring-2 focus-visible:ring-foco"
          >
            ƒ
          </span>
        </Dica>
      </span>
    </Linha>
  );
}

export type Agendamento = { rotulo: string; a_partir_de: string };

/**
 * Classe B: valor com vigência. Mostra o valor de hoje, desde quando vale e as mudanças agendadas; "Mudar" abre
 * o balão de vigência. Valor + Enter + Enter grava (padrão: mudança a partir de hoje, ou do 1º do mês seguinte).
 */
/** Quem mostra o vínculo pode oferecer "Corrigir admissão" quando a data pedida é antes dela (`antes_da_admissao`). */
export const CorrecaoDeAdmissao = createContext<((vinculoId: string, inicio: string) => void) | null>(null);

export function CampoVigencia({
  rotulo,
  campo,
  vinculoId,
  pessoaId,
  podeEditar,
  atual,
  desde,
  desdeAConfirmar = false,
  agendadas = [],
  opcoes,
  padrao = "hoje",
  formatarValor = (v) => v,
  rotuloNovo = `Novo ${rotulo.toLocaleLowerCase("pt-BR")}`,
  versao,
}: {
  rotulo: string;
  /** "Novo cargo", "Nova equipe". */
  rotuloNovo?: string;
  campo: SerieVigencia | "departamento";
  /** `versoes[campo]` do vínculo lido; o servidor recusa (409) se a série mudou desde então. */
  versao: string;
  vinculoId: string;
  pessoaId: string;
  podeEditar: boolean;
  atual: { valor: string; rotulo: ReactNode; texto?: string } | null;
  desde: string | null;
  /** A vigência começa na admissão, que ainda não foi informada (D47). A pendência fica só na linha Admissão. */
  desdeAConfirmar?: boolean;
  agendadas?: Agendamento[];
  /** Escolha entre opções (cargo, equipe); sem opções, o valor é em reais (salário individual). */
  opcoes?: readonly OpcaoSeletor<string>[];
  padrao?: "hoje" | "proximo_mes";
  formatarValor?: (v: string) => string;
}) {
  const [aberto, setAberto] = useState(false);
  const ancora = useRef<HTMLDivElement>(null);
  return (
    <Linha rotulo={rotulo}>
      <div ref={ancora} className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
        <span className={atual ? "font-medium" : "text-texto-fraco"}>{atual?.rotulo ?? "—"}</span>
        {desde && <span className="text-sm text-texto-fraco tabular-nums">desde {formatarDataCurta(desde)}</span>}
        {desdeAConfirmar && <span className="text-sm text-texto-fraco">desde a admissão</span>}
        {agendadas.map((a) => (
          <span key={a.a_partir_de} className="inline-flex items-center gap-1 rounded-full bg-info-fundo px-2 py-0.5 text-xs font-medium text-info">
            <CalendarClock aria-hidden className="size-3" />
            <span className="sr-only">Mudança agendada: </span>→ {a.rotulo} em {formatarDataCurta(a.a_partir_de)}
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
        <PainelVigencia
          rotulo={rotulo}
          campo={campo}
          vinculoId={vinculoId}
          pessoaId={pessoaId}
          atual={atual}
          desde={desde}
          opcoes={opcoes}
          padrao={padrao}
          formatarValor={formatarValor}
          rotuloNovo={rotuloNovo}
          versao={versao}
          aoFechar={() => setAberto(false)}
        />
      </Balao>
    </Linha>
  );
}

/**
 * A escala como opção de seletor: `equipe:<id>` (plantão 12x36, turno da equipe) ou `<tipo>:<turno>` fora do plantão.
 */
export function opcaoDeEscala(e: { tipo: TipoEscala; equipe?: { id: string } | null; turno?: Turno | null }): string {
  return e.equipe ? `equipe:${e.equipe.id}` : `${e.tipo}:${e.turno ?? ""}`;
}

export function escalaDeOpcao(v: string): ValorEscala {
  const [a = "", b = ""] = v.split(":");
  if (a === "equipe") return { tipo: "plantao_12x36", equipe_id: b, turno: null };
  return {
    tipo: a as TipoEscala,
    equipe_id: null,
    turno: b === "D" || b === "N" ? b : null,
  };
}

/** "1.234,56" ou "1234,56" → centavos. */
export function lerReais(t: string): number | null {
  const limpo = t.replace(/[R$\s.]/g, "").replace(",", ".");
  if (!/^\d+(\.\d{1,2})?$/.test(limpo)) return null;
  return Math.round(Number(limpo) * 100);
}

export function formatarReais(centavos: number): string {
  return (centavos / 100).toLocaleString("pt-BR", {
    style: "currency",
    currency: "BRL",
  });
}

function PainelVigencia({
  rotulo,
  campo,
  vinculoId,
  pessoaId,
  atual,
  desde,
  opcoes,
  padrao,
  formatarValor,
  rotuloNovo,
  versao,
  aoFechar,
}: {
  rotulo: string;
  rotuloNovo: string;
  versao: string;
  campo: SerieVigencia | "departamento";
  vinculoId: string;
  pessoaId: string;
  atual: { valor: string; rotulo: ReactNode; texto?: string } | null;
  desde: string | null;
  opcoes: readonly OpcaoSeletor<string>[] | undefined;
  padrao: "hoje" | "proximo_mes";
  formatarValor: (v: string) => string;
  aoFechar: () => void;
}) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const hj = hoje();
  const [valor, setValor] = useState<string>(opcoes ? (opcoes.find((o) => o.valor !== atual?.valor)?.valor ?? "") : "");
  const [data, setData] = useState<string>(padrao === "hoje" ? hj : primeiroDoProximoMes(hj));
  const [tipo, setTipo] = useState<"mudanca" | "correcao">("mudanca");
  const [motivo, setMotivo] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [antesDaAdmissao, setAntesDaAdmissao] = useState<string | null>(null);
  const corrigirAdmissao = useContext(CorrecaoDeAdmissao);
  const [salvando, setSalvando] = useState(false);
  // Motivo obrigatório (ficha F1): só na correção de valor financeiro (aqui, o salário individual).
  const motivoObrigatorio = tipo === "correcao" && campo === "salario";
  const nomeNovo = opcoes
    ? opcoes.find((o) => o.valor === valor)?.rotulo
    : valor.trim() === "" && atual?.valor
      ? "salário do cargo"
      : lerReais(valor) !== null
        ? formatarReais(lerReais(valor)!)
        : null;
  const nomeAtual = atual ? (atual.texto ?? (typeof atual.rotulo === "string" ? atual.rotulo : formatarValor(atual.valor))) : "—";

  useEffect(() => {
    setErro(null);
    setAntesDaAdmissao(null);
  }, [valor, data, tipo, motivo]);

  async function salvar(dataFinal = data) {
    // Salário vazio = volta a valer o salário do cargo (só quando há um individual hoje).
    const centavos = opcoes ? null : valor.trim() === "" ? null : lerReais(valor);
    if (!opcoes && valor.trim() !== "" && centavos === null) return setErro("Valor inválido. Use, por exemplo, 2.450,00.");
    // `atual.valor` do salário é o individual em centavos ("" quando vale o do cargo).
    if (!opcoes && valor.trim() === "" && !atual?.valor) return setErro("Informe o novo valor.");
    const v = opcoes ? valor : centavos === null ? "" : String(centavos);
    if (tipo === "mudanca" && v === (atual?.valor ?? "")) return setErro(`Escolha um valor diferente do atual.`);
    if (motivoObrigatorio && !motivo.trim()) return setErro("Informe o motivo da correção.");
    const comum = {
      a_partir_de: dataFinal,
      tipo,
      motivo: motivo.trim() || null,
      versao,
    };
    setSalvando(true);
    try {
      const perfil =
        campo === "departamento"
          ? await mudarDepartamento(vinculoId, { ...comum, valor: v })
          : campo === "cargo"
            ? await mudarVigencia(vinculoId, "cargo", { ...comum, valor: v })
            : campo === "escala"
              ? await mudarVigencia(vinculoId, "escala", {
                  ...comum,
                  valor: escalaDeOpcao(v),
                })
              : await mudarVigencia(vinculoId, "salario", {
                  ...comum,
                  valor: centavos,
                });
      qc.setQueryData(chavesPessoas.perfil(pessoaId), perfil);
      void qc.invalidateQueries({ queryKey: ["pessoas", "lista"] });
      aoFechar();
      avisar(
        tipo === "correcao"
          ? `${rotulo} corrigido.`
          : dataFinal > hj
            ? `Mudança agendada para ${formatarData(dataFinal)}.`
            : `${rotulo} alterado a partir de ${formatarData(dataFinal)}.`,
      );
    } catch (e) {
      // Outra pessoa mexeu nesta série depois da leitura: relê o perfil para a próxima tentativa.
      if (eErroApi(e, 409)) void qc.invalidateQueries({ queryKey: chavesPessoas.perfil(pessoaId) });
      setErro(mensagemDeErro(e));
      if (eErroApi(e, 422, "antes_da_admissao")) setAntesDaAdmissao(dataFinal);
    } finally {
      setSalvando(false);
    }
  }

  // Na captura: o Enter grava antes que o campo ou o seletor (fechado) o tratem. Na lista aberta, escolhe a opção.
  function teclas(e: KeyboardEvent) {
    if (e.key !== "Enter") return;
    const alvo = e.target as HTMLElement;
    if (alvo.closest("[role=listbox]") || alvo.getAttribute("role") === "combobox") return;
    const seletorFechado = alvo.getAttribute("aria-haspopup") === "listbox" && alvo.getAttribute("aria-expanded") !== "true";
    if (alvo.tagName === "BUTTON" && !seletorFechado) return;
    e.preventDefault();
    e.stopPropagation();
    const digitada = alvo instanceof HTMLInputElement && alvo.placeholder === "dd/mm/aaaa" ? lerData(alvo.value) : null;
    void salvar(digitada ?? data);
  }

  return (
    <div onKeyDownCapture={teclas} className="flex w-96 max-w-full flex-col gap-3 max-md:w-full">
      <p className="font-semibold">
        {rotulo}: <span className="text-texto-suave">{nomeAtual}</span> → <span className="text-primaria">{nomeNovo ?? "…"}</span>
      </p>
      {opcoes ? (
        <Seletor rotulo={rotuloNovo} opcoes={opcoes} valor={valor} aoMudar={setValor} />
      ) : (
        <Campo
          rotulo="Novo valor (R$)"
          inputMode="decimal"
          autoComplete="off"
          data-autofocus
          placeholder="0,00"
          value={valor}
          onChange={(e) => setValor(e.target.value)}
          {...(atual?.valor ? { dica: "Vazio: volta a valer o salário do cargo." } : {})}
        />
      )}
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
            ? `O anterior valeu até ${formatarData(somarDias(data, -1))}.`
            : `Estava errado desde ${desde ? formatarData(desde) : "o início"}: o valor é trocado no lugar, sem nova vigência.`}
        </p>
      </div>
      {tipo === "mudanca" && data > hj && (
        <p className="flex items-center gap-2 rounded-xl bg-info-fundo px-3 py-2 text-sm text-info">
          <CalendarClock aria-hidden className="size-4 shrink-0" />
          <span className="text-texto">Fica agendada: até lá, vale o atual.</span>
        </p>
      )}
      <Campo
        rotulo={motivoObrigatorio ? "Motivo" : "Motivo (opcional)"}
        value={motivo}
        autoComplete="off"
        onChange={(e) => setMotivo(e.target.value)}
      />
      {erro && (
        <Aviso tom="perigo">
          <span className="flex flex-col items-start gap-2">
            {erro}
            {antesDaAdmissao && corrigirAdmissao && (
              <Botao
                variante="secundaria"
                tamanho="pequeno"
                onClick={() => {
                  aoFechar();
                  corrigirAdmissao(vinculoId, antesDaAdmissao);
                }}
              >
                Corrigir admissão
              </Botao>
            )}
          </span>
        </Aviso>
      )}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" tamanho="pequeno" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao tamanho="pequeno" carregando={salvando} onClick={() => void salvar()}>
          Salvar
        </Botao>
      </div>
    </div>
  );
}
