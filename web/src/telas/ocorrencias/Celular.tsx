// Ocorrências no celular (ZERIS-FRONTEND §4): lista em cartões e um "Lançar ocorrência" simples. A grade completa
// (teclado, colar, extra com todos os campos) fica no computador. Sem valores de VA/VT/folha.
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeftRight, Link2, Paperclip, Plus } from "lucide-react";
import { useMemo, useRef, useState, useSyncExternalStore } from "react";
import { consultaTiposOcorrencia } from "@/api/ficha";
import {
  consultaGrade,
  type LinhaGrade,
  consultaSugestoes,
  criarOcorrencia,
  desfazerOcorrencia,
  ehExtra,
  type FiltroGrade,
  type PessoaSugerida,
  previaOcorrencia,
} from "@/api/ocorrencias";
import { Avatar } from "@/componentes/Avatar";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Seletor } from "@/componentes/ui/seletor";
import { type DataIso, hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { Combo } from "@/telas/ocorrencias/Combo";
import { ddmm, diaSemanaCurto, resumoDias, rotuloCompetencia, textoImpacto } from "@/telas/ocorrencias/entrada";
import { Impacto, rotuloExtra, SeloLegado } from "@/telas/ocorrencias/Grade";
import { consultaEu } from "@/api/consultas";
import { consultaConcessoes, perdaoDe, ROTULO_ALCANCE } from "@/api/concessoes";

const CONSULTA_CELULAR = "(max-width: 47.99rem)";
const assinar = (aviso: () => void) => {
  const m = globalThis.matchMedia?.(CONSULTA_CELULAR);
  m?.addEventListener("change", aviso);
  return () => m?.removeEventListener("change", aviso);
};
/** Tela estreita (abaixo do `md`): a grade dá lugar à lista em cartões. Só uma das duas é montada. */
export function useCelular(): boolean {
  return useSyncExternalStore(assinar, () => globalThis.matchMedia?.(CONSULTA_CELULAR).matches === true);
}

export function ListaCelular({
  filtro,
  podeEditar,
  pessoaFixa = null,
  visivel,
  aoAbrir,
  aoPessoa,
}: {
  filtro: FiltroGrade;
  podeEditar: boolean;
  pessoaFixa?: PessoaSugerida | null;
  /** Recorte por situação da pessoa (Ativos, Afastados…); sem isso, todas. */
  visivel?: ((l: LinhaGrade) => boolean) | undefined;
  /** Toque no cartão: abre o detalhe. Sem isso (ficha da pessoa), o cartão é só leitura. */
  aoAbrir?: (l: LinhaGrade) => void;
  aoPessoa?: (pessoaId: string) => void;
}) {
  const pagina = useQuery({ ...consultaGrade(filtro), placeholderData: keepPreviousData });
  const { data: eu } = useQuery(consultaEu);
  const { data: concessoes } = useQuery({ ...consultaConcessoes, enabled: eu?.capacidades.editar_dados === true });
  const [lancando, setLancando] = useState(false);
  const itens = useMemo(() => (pagina.data?.itens ?? []).filter((l) => !visivel || visivel(l)), [pagina.data, visivel]);
  return (
    <div className="flex flex-col gap-3">
      {podeEditar && (
        <Botao onClick={() => setLancando(true)} className="self-stretch">
          <Plus aria-hidden className="size-4" />
          Lançar ocorrência
        </Botao>
      )}
      {pagina.isPending && <span className="esqueleto h-20 rounded-2xl" />}
      {pagina.isError && <Aviso tom="perigo">{mensagemDeErro(pagina.error)}</Aviso>}
      {!pagina.isPending && itens.length === 0 && <p className="px-1 text-texto-suave">Nenhuma ocorrência em {rotuloCompetencia(filtro.competencia)}.</p>}
      <ul aria-label={`Ocorrências de ${rotuloCompetencia(filtro.competencia)}`} className="flex flex-col gap-2">
        {itens.map((l) => {
          const extra = rotuloExtra(l);
          return (
            <li key={l.id} className="relative flex flex-col gap-1.5 rounded-2xl bg-superficie px-4 py-3 shadow-suave">
              {aoAbrir && (
                <button
                  type="button"
                  onClick={() => aoAbrir(l)}
                  aria-label={`${l.tipo_nome} de ${l.pessoa_nome ?? l.extra?.fornecedor_nome ?? "—"}, ${ddmm(l.inicio)}`}
                  className="absolute inset-0 rounded-2xl outline-none focus-visible:ring-2 focus-visible:ring-foco"
                />
              )}
              <div className="pointer-events-none relative flex items-center justify-between gap-3">
                <span className="flex min-w-0 items-center gap-2.5">
                  {l.pessoa_id && <Avatar nome={l.pessoa_nome ?? "—"} login={l.pessoa_id} matiz={null} simbolo={null} className="size-9 text-xs" />}
                  {l.pessoa_id && aoPessoa ? (
                    <button type="button" onClick={() => aoPessoa(l.pessoa_id!)} className="pointer-events-auto flex min-h-11 min-w-0 items-center truncate rounded font-medium outline-none focus-visible:ring-2 focus-visible:ring-foco">
                      {l.pessoa_nome}
                    </button>
                  ) : (
                    <span className="truncate font-medium">{l.pessoa_nome ?? l.extra?.fornecedor_nome ?? "—"}</span>
                  )}
                </span>
                <span className="text-sm whitespace-nowrap text-texto-suave tabular-nums">
                  {ddmm(l.inicio)} {diaSemanaCurto(l.inicio)}
                  {l.fim && l.fim !== l.inicio && ` a ${ddmm(l.fim)}`}
                </span>
              </div>
              <div className="pointer-events-none relative flex flex-wrap items-center gap-x-2 text-sm">
                <span>{l.tipo_nome}</span>
                {extra && <span className="text-texto-fraco">· {extra}</span>}
                {perdaoDe(concessoes, l.id) && <span className="text-info">· perdoado · {ROTULO_ALCANCE[perdaoDe(concessoes, l.id)!.alcance ?? "beneficios"]}</span>}
                {l.cobre && (
                  <span className="flex items-center gap-1 text-texto-suave">
                    <Link2 aria-hidden className="size-3.5" />
                    {l.cobre.tipo_nome} {ddmm(l.cobre.inicio)}
                  </span>
                )}
                {l.troca && (
                  <span className="flex items-center gap-1 text-texto-suave">
                    <ArrowLeftRight aria-hidden className="size-3.5" />
                    Troca com {l.troca.substituto_nome}
                  </span>
                )}
              </div>
              <div className="pointer-events-none relative flex flex-wrap items-center justify-between gap-2 text-sm text-texto-suave">
                <Impacto texto={[resumoDias(l.impacto), textoImpacto(l.impacto)].filter(Boolean).join(" · ")} avisos={l.avisos} />
                {l.anexos > 0 ? (
                  <span className="flex items-center gap-1">
                    <Paperclip aria-hidden className="size-3.5" />
                    {l.anexos}
                    <span className="sr-only">{l.anexos === 1 ? "anexo" : "anexos"}</span>
                  </span>
                ) : l.importacao ? (
                  <SeloLegado l={l} />
                ) : l.sem_anexo ? (
                  <span className="text-xs text-aviso">sem anexo</span>
                ) : null}
              </div>
            </li>
          );
        })}
      </ul>
      <Dialogo aberto={lancando} aoFechar={() => setLancando(false)} titulo="Lançar ocorrência">
        {lancando && <FormSimples aoFechar={() => setLancando(false)} competencia={filtro.competencia} pessoaFixa={pessoaFixa} />}
      </Dialogo>
    </div>
  );
}

/** Data, pessoa, tipo, até e observação; a prévia do impacto aparece antes de lançar. Extra fica para a grade. */
/** Lançamento simples (sem extra): no celular e no detalhe do plantão do calendário da escala, que já traz a data e o tipo. */
export function FormSimples({
  aoFechar,
  competencia,
  pessoaFixa,
  dataInicial,
  tipoInicial = "",
}: {
  aoFechar: () => void;
  competencia: string;
  pessoaFixa: PessoaSugerida | null;
  dataInicial?: DataIso;
  tipoInicial?: string;
}) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const hj = hoje();
  const [inicio, setInicio] = useState<DataIso | null>(dataInicial ?? (hj.startsWith(competencia) ? hj : `${competencia}-01`));
  const [fim, setFim] = useState<DataIso | null>(null);
  const [texto, setTexto] = useState(pessoaFixa?.nome ?? "");
  const [pessoa, setPessoa] = useState<PessoaSugerida | null>(pessoaFixa);
  const [tipoId, setTipoId] = useState(tipoInicial);
  const [obs, setObs] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [gravando, setGravando] = useState(false);
  const chave = useRef(crypto.randomUUID());
  const { data: tipos = [] } = useQuery(consultaTiposOcorrencia);
  // Extra e troca têm caminho próprio (a grade e "Registrar troca"): fora do lançamento simples.
  const opcoesTipo = tipos.filter((t) => t.ativo && !ehExtra(t.efeito) && t.efeito !== "troca");
  const termo = pessoa ? "" : texto.trim();
  const sugestoes = useQuery({ ...consultaSugestoes(termo, inicio ?? hj), enabled: termo.length > 0, placeholderData: keepPreviousData });
  const fimValido = !fim || !inicio || fim >= inicio;
  const dados = inicio && pessoa && tipoId && fimValido ? { pessoa_id: pessoa.pessoa_id, tipo_id: tipoId, inicio, fim: fim && fim !== inicio ? fim : null, observacao: obs.trim() || null } : null;
  const previa = useQuery({
    queryKey: ["ocorrencias", "previa", null, dados, null],
    queryFn: () => previaOcorrencia(dados!),
    enabled: !!dados,
    retry: false,
  });

  async function lancar() {
    if (!dados) return setErro(!fimValido ? "A data final é antes do início." : "Informe data, pessoa e tipo.");
    setGravando(true);
    setErro(null);
    try {
      const r = await criarOcorrencia(dados, null, chave.current);
      void qc.invalidateQueries({ queryKey: ["ocorrencias", "grade"] });
      void qc.invalidateQueries({ queryKey: ["escala"] });
      aoFechar();
      avisar("Ocorrência lançada.", "sucesso", {
        acao: {
          rotulo: "Desfazer",
          aoClicar: () =>
            void desfazerOcorrencia(r.id)
              .then(() => {
                void qc.invalidateQueries({ queryKey: ["ocorrencias", "grade"] });
                void qc.invalidateQueries({ queryKey: ["escala"] });
                avisar("Lançamento desfeito.", "sucesso");
              })
              .catch((e) => avisar(mensagemDeErro(e) ?? "Não foi possível desfazer.", "perigo")),
        },
      });
    } catch (e) {
      setErro(mensagemDeErro(e) ?? "Não foi possível lançar.");
      setGravando(false);
    }
  }

  return (
    <form
      noValidate
      onSubmit={(e) => {
        e.preventDefault();
        void lancar();
      }}
      className="flex flex-col gap-4"
    >
      <CampoData rotulo="Data" valor={inicio} aoMudar={setInicio} />
      {!pessoaFixa && (
        <div className="flex flex-col gap-1.5">
          <span aria-hidden className="text-sm font-medium text-texto-suave">
            Pessoa
          </span>
          <Combo
            rotulo="Pessoa"
            texto={texto}
            aoMudarTexto={(t) => {
              setTexto(t);
              setPessoa(null);
            }}
            opcoes={(termo ? (sugestoes.data ?? []) : []).map((s) => ({ chave: s.pessoa_id, rotulo: s.nome, texto: s.nome, detalhe: s.equipe_codigo ?? undefined }))}
            aoEscolher={(id) => {
              const s = sugestoes.data?.find((x) => x.pessoa_id === id);
              if (s) {
                setPessoa(s);
                setTexto(s.nome);
              }
            }}
            placeholder="Nome"
            vazio={sugestoes.isFetching ? "Buscando…" : "Ninguém com esse nome."}
            className="h-11 rounded-xl border border-borda-controle bg-campo px-3.5"
          />
        </div>
      )}
      <div className="flex flex-col gap-1.5">
        <span aria-hidden className="text-sm font-medium text-texto-suave">
          Tipo
        </span>
        <Seletor rotulo="Tipo" opcoes={[{ valor: "", rotulo: "Escolha" }, ...opcoesTipo.map((t) => ({ valor: t.id, rotulo: t.nome }))]} valor={tipoId} aoMudar={setTipoId} />
        <span className="text-xs text-texto-fraco">Extra se lança na grade, no computador.</span>
      </div>
      <CampoData rotulo="Até (opcional)" valor={fim} aoMudar={setFim} erro={fimValido ? null : "Antes do início."} />
      <Campo rotulo="Observação (opcional)" autoComplete="off" value={obs} onChange={(e) => setObs(e.target.value)} />
      {previa.data && (
        <p aria-live="polite" className="rounded-xl bg-texto/6 px-3.5 py-2.5 text-sm">
          {[resumoDias(previa.data.impacto), textoImpacto(previa.data.impacto)].filter(Boolean).join(" · ")}
          {previa.data.duplicatas.length > 0 && <span className="text-aviso"> · já existe uma parecida</span>}
        </p>
      )}
      {erro && <Aviso tom="perigo">{erro}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao type="submit" carregando={gravando}>
          Lançar
        </Botao>
      </div>
    </form>
  );
}
