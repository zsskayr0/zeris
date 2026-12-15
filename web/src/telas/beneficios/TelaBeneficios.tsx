// Benefícios do mês (F3, fatia 2): o rascunho da apuração de VA, VT e adiantamento da competência, por pessoa.
// Calcular só a Direção; ajustar, quem tem "Conceder ajuste" (D46). Conta, pendências e "Como chegou" vêm do servidor.
// Recalcular mantém os ajustes; um item que deixou de valer sai com o ajuste, então a tela confirma antes.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useSearch, Link } from "@tanstack/react-router";
import { Calculator, Download, RefreshCw } from "lucide-react";
import { type ReactNode, useRef, useState } from "react";
import {
  ajustar,
  type Apuracao,
  calcular,
  chavesApuracao,
  consultaApuracao,
  exportarApuracao,
  type ItemApuracao,
  type LinhaApuracao,
  ROTULO_RUBRICA,
  type Rubrica,
} from "@/api/apuracao";
import { consultaEu } from "@/api/consultas";
import { chavesFechamento, consultaCompensacoes, consultaFechamento } from "@/api/fechamento";
import { salvarArquivo } from "@/api/exportacao";
import { permissoesPagamento } from "@/api/pagamentos";
import { BotaoComoChegou } from "@/componentes/apuracao/ComoChegou";
import { conceder, relerAposConcessao } from "@/api/concessoes";
import { Segmentos } from "@/componentes/ui/segmentos";
import { formatarReais } from "@/componentes/pessoas/edicao";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { Dialogo } from "@/componentes/ui/dialogo";
import { formatarData, hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { SeletorCompetencia } from "@/telas/ocorrencias/Competencia";
import { rotuloCompetencia } from "@/telas/ocorrencias/entrada";
import { Valor } from "@/telas/pagamentos/pecas";
import { BarraFechamento, BloqueiosEPendencias, Compensacoes, FaixaDeriva } from "./Fechamento";

export type BuscaBeneficios = { competencia?: string | undefined };

type Ajustando = { item: ItemApuracao; nome: string };
type Removido = { nome: string; rubrica: Rubrica };

export function TelaBeneficios() {
  const busca = useSearch({ strict: false }) as BuscaBeneficios;
  const navigate = useNavigate();
  const competencia = busca.competencia ?? hoje().slice(0, 7);
  const { data: eu } = useQuery(consultaEu);
  const { lancar: dirige } = permissoesPagamento(eu);
  const q = useQuery(consultaApuracao(competencia));
  // Sem fechamento (erro ou ainda sem rota), a tela segue como rascunho.
  const fq = useQuery({ ...consultaFechamento(competencia), retry: false });
  const comp = useQuery({ ...consultaCompensacoes, retry: false });
  const f = fq.data ?? null;
  // Depois de aprovar, M não se recalcula nem se ajusta: só pela retificação.
  const podeCalcular = dirige && (!f || f.estado === "rascunho");
  const podeAjustar = eu?.capacidades.conceder_ajuste === true;
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [calculando, setCalculando] = useState(false);
  const [confirmando, setConfirmando] = useState(false);
  const [ajustando, setAjustando] = useState<Ajustando | null>(null);
  const [removidos, setRemovidos] = useState<{ competencia: string; itens: Removido[] } | null>(null);

  const ap = q.data;
  const calculada = !!ap && ap.linhas.length > 0;
  const ajustados = ap ? itens(ap).filter((i) => i.ajuste).length : 0;

  async function rodar() {
    setConfirmando(false);
    setCalculando(true);
    const antes = ap;
    try {
      const r = await calcular(competencia, crypto.randomUUID());
      qc.setQueryData(chavesApuracao.competencia(competencia), r.apuracao);
      void qc.invalidateQueries({ queryKey: ["apuracao", "previsto"] });
      void qc.invalidateQueries({ queryKey: chavesFechamento.todos }); // bloqueios, pendências e totais
      const nomes = new Map((antes?.linhas ?? []).map((l) => [l.vinculo_id, l.nome]));
      const perdidos = r.removidos.filter((x) => x.tinha_ajuste).map((x) => ({ nome: nomes.get(x.vinculo_id) ?? "—", rubrica: x.rubrica }));
      setRemovidos(perdidos.length ? { competencia, itens: perdidos } : null);
      avisar(antes && antes.linhas.length > 0 ? "Recalculado." : "Calculado.");
    } catch (x) {
      avisar(mensagemDeErro(x) ?? "Não foi possível calcular.", "perigo");
    } finally {
      setCalculando(false);
    }
  }

  async function exportar() {
    try {
      const { arquivo, nome } = await exportarApuracao(competencia);
      salvarArquivo(arquivo, nome);
    } catch (x) {
      avisar(mensagemDeErro(x) ?? "Não foi possível exportar.", "perigo");
    }
  }

  const mudaBase = ap ? itens(ap).filter((i) => i.base_mudou).length : 0;
  return (
    <div className="flex flex-col gap-5">
      <h1 className="text-3xl font-bold tracking-tight">Benefícios do mês</h1>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <SeletorCompetencia
          competencia={competencia}
          aoMudar={(c) => void navigate({ to: "/beneficios", search: { competencia: c }, replace: true } as never)}
        />
        <div className="flex flex-wrap items-center gap-2">
          {eu?.capacidades.administrar_plataforma && (
            <Link
              to="/paralelo"
              search={{ competencia }}
              className="inline-flex h-10 items-center rounded-xl px-3 font-semibold text-texto-suave transition-colors hover:bg-texto/8"
            >
              Em paralelo
            </Link>
          )}
          <Link
            to="/folha"
            search={{ competencia }}
            className="inline-flex h-10 items-center rounded-xl px-3 font-semibold text-texto-suave transition-colors hover:bg-texto/8"
          >
            Folha do mês
          </Link>
          {calculada && (
            <Botao variante="secundaria" onClick={() => void exportar()}>
              <Download aria-hidden className="size-4" />
              Exportar
            </Botao>
          )}
          {podeCalcular && ap && (
            <Botao carregando={calculando} onClick={() => (calculada && ajustados > 0 ? setConfirmando(true) : void rodar())}>
              {calculada ? <RefreshCw aria-hidden className="size-4" /> : <Calculator aria-hidden className="size-4" />}
              {calculada ? "Recalcular" : "Calcular"}
            </Botao>
          )}
        </div>
      </div>

      {q.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(q.error)}</Aviso>
      ) : !ap ? (
        <div className="esqueleto h-60 rounded-3xl" />
      ) : !calculada ? (
        <p className="rounded-3xl bg-superficie px-5 py-10 text-center text-texto-suave shadow-suave">
          Nada calculado em {rotuloCompetencia(competencia)}.
        </p>
      ) : (
        <>
          {removidos?.competencia === competencia && (
            <Aviso tom="aviso">
              Saíram com ajuste: {removidos.itens.map((r) => `${r.nome} (${ROTULO_RUBRICA[r.rubrica]})`).join(", ")}.
            </Aviso>
          )}
          {mudaBase > 0 && (
            <Aviso tom="aviso">
              O calculado mudou em {mudaBase === 1 ? "1 valor ajustado" : `${mudaBase} valores ajustados`}: confira.
            </Aviso>
          )}
          {f && <BarraFechamento f={f} dirige={dirige} />}
          {f && <FaixaDeriva f={f} dirige={dirige} />}
          {f && <BloqueiosEPendencias f={f} dirige={dirige} />}
          <Totais ap={ap} />
          <Tabela ap={ap} aoAjustar={podeAjustar ? { rascunho: !f || f.estado === "rascunho", abrir: (item, nome) => setAjustando({ item, nome }) } : null} />
        </>
      )}
      {comp.data && <Compensacoes lista={comp.data} dirige={dirige} />}

      <Dialogo aberto={confirmando} aoFechar={() => setConfirmando(false)} titulo={`Recalcular ${rotuloCompetencia(competencia)}?`} className="md:w-md">
        <div className="flex flex-col gap-4">
          <p>
            {ajustados === 1 ? "O ajuste fica" : `Os ${ajustados} ajustes ficam`}, menos o de quem deixar de entrar no mês: esse sai com o
            item.
          </p>
          <div className="flex justify-end gap-2">
            <Botao variante="fantasma" onClick={() => setConfirmando(false)}>
              Cancelar
            </Botao>
            <Botao onClick={() => void rodar()}>Recalcular</Botao>
          </div>
        </div>
      </Dialogo>
      <Dialogo
        aberto={ajustando !== null}
        aoFechar={() => setAjustando(null)}
        titulo={ajustando ? `Ajustar ${ROTULO_RUBRICA[ajustando.item.rubrica]}` : ""}
        descricao={ajustando ? `${ajustando.nome} · ${rotuloCompetencia(competencia)}` : undefined}
        className="md:w-md"
      >
        {ajustando && <FormAjuste item={ajustando.item} rascunho={!f || f.estado === "rascunho"} aoFechar={() => setAjustando(null)} />}
      </Dialogo>
    </div>
  );
}

const itens = (ap: Apuracao) => ap.linhas.flatMap((l) => [l.va, l.vt, l.adiantamento].filter((i): i is ItemApuracao => !!i));

function Totais({ ap }: { ap: Apuracao }) {
  const t = ap.totais;
  return (
    <div className="flex flex-col gap-2">
      <dl className="grid grid-cols-2 gap-3 md:grid-cols-4">
        <Total rotulo="VA" valor={<Valor centavos={t.va_centavos} />} />
        <Total rotulo="VT" valor={<Valor centavos={t.vt_centavos} />} />
        <Total rotulo="Adiantamento" valor={<Valor centavos={t.adiantamento_centavos} />} />
        <Total rotulo="Pendências" valor={<span className={cn("tabular-nums", t.pendentes > 0 && "text-aviso")}>{t.pendentes}</span>} />
      </dl>
      {ap.calculado_em && <p className="text-sm text-texto-fraco">Calculado em {formatarData(ap.calculado_em.slice(0, 10))}</p>}
    </div>
  );
}

function Total({ rotulo, valor }: { rotulo: string; valor: ReactNode }) {
  return (
    <div className="flex flex-col gap-0.5 rounded-2xl bg-superficie px-4 py-3 shadow-suave">
      <dt className="text-sm text-texto-suave">{rotulo}</dt>
      <dd className="font-display text-xl font-semibold">{valor}</dd>
    </div>
  );
}

// ── Tabela ──────────────────────────────────────────────────────────────────────────────────────────────────────────

/** Nulo sem a permissão "Conceder ajuste"; pendente só se preenche em rascunho. */
type AoAjustar = { rascunho: boolean; abrir: (item: ItemApuracao, nome: string) => void } | null;

const th = "px-3 py-2 text-right text-xs font-semibold tracking-wide whitespace-nowrap text-texto-fraco uppercase";
const td = "px-3 py-2 text-right align-top whitespace-nowrap tabular-nums";

function Tabela({ ap, aoAjustar }: { ap: Apuracao; aoAjustar: AoAjustar }) {
  return (
    <div className="overflow-x-auto rounded-3xl bg-superficie shadow-suave">
      <table className="w-full text-sm" aria-label={`Benefícios de ${rotuloCompetencia(ap.competencia)}`}>
        <thead className="border-b border-borda">
          <tr>
            <th rowSpan={2} scope="col" className={cn(th, "sticky left-0 z-10 bg-superficie text-left align-bottom")}>
              Pessoa
            </th>
            <th colSpan={4} scope="colgroup" className={cn(th, "border-l border-borda text-center")}>
              VA
            </th>
            <th colSpan={5} scope="colgroup" className={cn(th, "border-l border-borda text-center")}>
              VT
            </th>
            <th rowSpan={2} scope="col" className={cn(th, "border-l border-borda align-bottom")}>
              Adiantamento
            </th>
          </tr>
          <tr>
            {["Base", "Diferença", "Creditado", "Resultado"].map((c, i) => (
              <th key={`va-${c}`} scope="col" className={cn(th, i === 0 && "border-l border-borda")}>
                {c}
              </th>
            ))}
            {["Base", "Diferença", "Creditado", "Resultado", "Dias"].map((c, i) => (
              <th key={`vt-${c}`} scope="col" className={cn(th, i === 0 && "border-l border-borda")}>
                {c}
              </th>
            ))}
          </tr>
        </thead>
        <tbody className="divide-y divide-borda">
          {ap.linhas.map((l) => (
            <LinhaPessoa key={l.vinculo_id} l={l} aoAjustar={aoAjustar} />
          ))}
        </tbody>
      </table>
    </div>
  );
}

function LinhaPessoa({ l, aoAjustar }: { l: LinhaApuracao; aoAjustar: AoAjustar }) {
  const pendencias = (["va", "vt", "adiantamento"] as const).flatMap((r) => (l[r]?.pendencias ?? []).map((p) => `${ROTULO_RUBRICA[r]}: ${p}`));
  return (
    <tr className="group">
      {/* Fixa ao rolar a tabela para o lado; as pendências da pessoa ficam embaixo do nome. */}
      <th scope="row" className="sticky left-0 z-10 min-w-48 bg-superficie px-3 py-2 text-left align-top font-medium group-hover:bg-superficie-elevada">
        <span className="whitespace-nowrap">
          {l.nome}
          {l.matricula != null && <span className="ml-1.5 text-xs font-normal text-texto-fraco tabular-nums">{l.matricula}</span>}
        </span>
        {pendencias.length > 0 && (
          <ul aria-label="Pendências" className="mt-0.5 flex max-w-64 flex-col gap-0.5 text-xs font-normal text-aviso">
            {pendencias.map((p) => (
              <li key={p}>{p}</li>
            ))}
          </ul>
        )}
      </th>
      <CelulasRubrica l={l} rubrica="va" aoAjustar={aoAjustar} />
      <CelulasRubrica l={l} rubrica="vt" aoAjustar={aoAjustar} />
      <td className={cn(td, "border-l border-borda")}>{l.adiantamento ? <Resultado l={l} item={l.adiantamento} aoAjustar={aoAjustar} /> : <Nada />}</td>
    </tr>
  );
}

function CelulasRubrica({ l, rubrica, aoAjustar }: { l: LinhaApuracao; rubrica: "va" | "vt"; aoAjustar: AoAjustar }) {
  const item = l[rubrica];
  const colunas = rubrica === "vt" ? 5 : 4;
  if (!item)
    return (
      <td colSpan={colunas} className={cn(td, "border-l border-borda text-center")}>
        <Nada />
      </td>
    );
  const r = item.memoria.resultado;
  const parte = (v: number | undefined) => (r && v != null ? <Valor centavos={v} /> : <Nada />);
  return (
    <>
      <td className={cn(td, "border-l border-borda")}>{parte(r?.base_centavos)}</td>
      <td className={td}>{parte(r?.diferenca_centavos)}</td>
      <td className={td}>{parte(r?.creditado_centavos)}</td>
      <td className={td}>
        <Resultado l={l} item={item} aoAjustar={aoAjustar} />
      </td>
      {rubrica === "vt" && <td className={td}>{r?.dias != null ? r.dias : <Nada />}</td>}
    </>
  );
}

function Resultado({ l, item, aoAjustar }: { l: LinhaApuracao; item: ItemApuracao; aoAjustar: AoAjustar }) {
  return (
    <BotaoComoChegou
      item={item}
      nome={l.nome}
      pessoaId={l.pessoa_id}
      acao={
        aoAjustar && (aoAjustar.rascunho || item.valor_calculado != null)
          ? { rotulo: item.ajustado || item.ajuste ? "Mudar ajuste" : "Ajustar", aoClicar: () => aoAjustar.abrir(item, l.nome) }
          : undefined
      }
      podeRevogar={!!aoAjustar}
    />
  );
}

const Nada = () => <span className="text-texto-fraco">—</span>;

// ── Ajuste ──────────────────────────────────────────────────────────────────────────────────────────────────────────

/** "150,00", "-20" ou "− R$ 20,00" → centavos (o resultado pode ser negativo: crédito a mais). */
export function lerValorComSinal(t: string): number | null {
  const limpo = t.replace(/[R$\s.]/g, "").replace(",", ".").replace("−", "-");
  if (!/^-?\d+(\.\d{1,2})?$/.test(limpo)) return null;
  return Math.round(Number(limpo) * 100);
}
const textoValor = (c: number) => (c < 0 ? `-${formatarReais(-c).replace(/^R\$\s/, "")}` : formatarReais(c).replace(/^R\$\s/, ""));

type Modo = "valor" | "dias";

/** Dias inteiros, com sinal ("2", "+1", "-3"); vazio é nenhum. */
const lerDias = (t: string): number | null | undefined => {
  const limpo = t.trim().replace("−", "-");
  if (!limpo) return undefined;
  return /^[+-]?\d{1,2}$/.test(limpo) && Math.abs(Number(limpo)) <= 31 && Number(limpo) !== 0 ? Number(limpo) : null;
};

/**
 * Com cálculo, concede-se um valor final (que o recálculo mantém) ou ± dias de VA/VT (D46). Pendente, o valor é
 * manual. O ajuste por diferença, de antes das concessões, só pode ser tirado, com motivo.
 */
function FormAjuste({ item, rascunho, aoFechar }: { item: ItemApuracao; rascunho: boolean; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const calculado = item.memoria.sem_concessoes ?? item.valor_calculado ?? null;
  const pendente = item.valor_calculado == null;
  const comDias = !pendente && item.rubrica !== "adiantamento";
  const [modo, setModo] = useState<Modo>("valor");
  const [texto, setTexto] = useState(item.valor_final != null ? textoValor(item.valor_final) : "");
  const [diasVa, setDiasVa] = useState("");
  const [diasVt, setDiasVt] = useState("");
  const [motivo, setMotivo] = useState("");
  const [erros, setErros] = useState<{ valor?: string; dias?: string; motivo?: string; geral?: string }>({});
  const [salvando, setSalvando] = useState<"salvar" | "tirar" | null>(null);
  const chave = useRef(crypto.randomUUID());
  const final = lerValorComSinal(texto);
  const diferencaAntiga = rascunho && item.ajuste && item.ajuste.valor_concedido == null;

  async function enviar(tirar: boolean) {
    const e: typeof erros = {};
    const va = lerDias(diasVa);
    const vt = lerDias(diasVt);
    if (!tirar) {
      if (modo === "valor") {
        if (final == null) e.valor = "Valor não reconhecido.";
        else if (!pendente && final === item.valor_final) e.valor = "Igual ao atual.";
      } else if (va === null || vt === null || (va === undefined && vt === undefined)) e.dias = "Informe os dias (de -31 a 31).";
    }
    if (!motivo.trim()) e.motivo = "Informe o motivo.";
    setErros(e);
    if (Object.keys(e).length) return;
    setSalvando(tirar ? "tirar" : "salvar");
    try {
      const m = motivo.trim();
      const alvo = { vinculo_id: item.vinculo_id, competencia: item.competencia, motivo: m };
      if (tirar) await ajustar(item.id, { valor_centavos: null, motivo: m, versao: item.versao }, chave.current);
      else if (pendente) await ajustar(item.id, { valor_centavos: final!, motivo: m, versao: item.versao }, chave.current);
      else if (modo === "valor") await conceder({ tipo: "valor", rubrica: item.rubrica, valor: final!, ...alvo }, chave.current);
      else await conceder({ tipo: "dias", ...(va ? { dias_va: va } : {}), ...(vt ? { dias_vt: vt } : {}), ...alvo }, chave.current);
      // Item, totais e avisos são do servidor.
      relerAposConcessao(qc);
      aoFechar();
      avisar(tirar ? "Ajuste tirado." : "Ajuste salvo.");
    } catch (x) {
      setErros({ geral: mensagemDeErro(x) ?? "Não foi possível salvar." });
      void qc.invalidateQueries({ queryKey: chavesApuracao.competencia(item.competencia) });
      chave.current = crypto.randomUUID();
    } finally {
      setSalvando(null);
    }
  }

  return (
    <form
      noValidate
      onSubmit={(e) => {
        e.preventDefault();
        void enviar(false);
      }}
      className="flex flex-col gap-4"
    >
      {comDias && (
        <Segmentos
          rotulo="O que ajustar"
          opcoes={[
            { valor: "valor", rotulo: "Valor final" },
            { valor: "dias", rotulo: "Dias" },
          ]}
          valor={modo}
          aoMudar={setModo}
          className="self-start"
        />
      )}
      {calculado != null && (
        <p className="flex items-baseline justify-between gap-3">
          <span className="text-texto-suave">Calculado</span>
          <Valor centavos={calculado} />
        </p>
      )}
      {modo === "valor" ? (
        <Campo
          rotulo={pendente ? "Valor" : "Valor final"}
          inputMode="decimal"
          autoComplete="off"
          data-autofocus
          value={texto}
          onChange={(e) => setTexto(e.target.value)}
          erro={erros.valor}
        />
      ) : (
        <div className="grid grid-cols-2 gap-3">
          <Campo rotulo="Dias de VA" autoComplete="off" placeholder="+1" value={diasVa} onChange={(e) => setDiasVa(e.target.value)} erro={erros.dias} />
          <Campo rotulo="Dias de VT" autoComplete="off" placeholder="-1" value={diasVt} onChange={(e) => setDiasVt(e.target.value)} />
        </div>
      )}
      <Campo rotulo="Motivo" autoComplete="off" value={motivo} onChange={(e) => setMotivo(e.target.value)} erro={erros.motivo} />
      {erros.geral && <Aviso tom="perigo">{erros.geral}</Aviso>}
      <div className="flex flex-wrap justify-end gap-2">
        {diferencaAntiga && (
          <Botao variante="fantasma" className="mr-auto" carregando={salvando === "tirar"} onClick={() => void enviar(true)}>
            Tirar ajuste
          </Botao>
        )}
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao type="submit" carregando={salvando === "salvar"}>
          Salvar
        </Botao>
      </div>
    </form>
  );
}
