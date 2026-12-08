// "Vínculo e contrato", campos da fatia 1b (spec §5.4): início das atividades, contabilidade, especialidade, departamento,
// sindicato e contribuição, ASO e experiência com prorrogações. Entra dentro de cada vínculo da aba.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { CalendarPlus, Hourglass } from "lucide-react";
import { useState } from "react";
import {
  alterarCampoVinculo,
  type CampoVinculo,
  consultaDepartamentos,
  consultaSindicatos,
  definirExperiencia,
  type Experiencia,
  opcoesDe,
  type PerfilCompleto,
  excluirProrrogacao,
  prorrogar,
  ROTULO_CONTRIBUICAO,
  type ValorCampo,
  type VinculoCompleto,
} from "@/api/ficha";
import { chavesPessoas } from "@/api/pessoas";
import { type Agendamento, Calculado, CampoSimples, CampoVigencia, formatarReais, Linha, lerReais, valorDoTexto } from "@/componentes/pessoas/edicao";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { formatarData, formatarDataCurta, hoje, somarDias } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { BotaoAdicionar, Excluir, Vazio } from "./comum";

const sn = (b: boolean | null | undefined) => (b == null ? null : String(b));
const vigente = <L extends { inicio: string; fim?: string | null }>(l: L[], d: string) => l.find((x) => x.inicio <= d && (x.fim == null || d < x.fim));

/** Dias entre duas datas ISO (b − a). */
function diasEntre(a: string, b: string): number {
  return Math.round((Date.parse(`${b}T12:00:00Z`) - Date.parse(`${a}T12:00:00Z`)) / 86_400_000);
}

/** Linhas da fatia 1b dentro da lista do vínculo (as de cargo, equipe e salário vêm antes). */
export function CamposContrato({ p, v, podeEditar }: { p: PerfilCompleto; v: VinculoCompleto; podeEditar: boolean }) {
  const { data: departamentos } = useQuery(consultaDepartamentos);
  const { data: sindicatos } = useQuery(consultaSindicatos);
  const hj = hoje();
  const aberto = v.encerramento == null && !v.encerramento_desconhecido;
  const editavel = podeEditar && aberto;
  if (v.tipo === "externo_extra") return null;
  const ref = v.encerramento && v.encerramento < hj ? v.encerramento : hj;
  const dep = vigente(v.departamento, ref);
  const agDep: Agendamento[] = v.departamento.filter((x) => x.inicio > hj).map((x) => ({ rotulo: x.valor.nome, a_partir_de: x.inicio }));
  // O PATCH do vínculo devolve o perfil: a versão nova é a do vínculo.
  const gravar = (c: CampoVinculo, valor: ValorCampo | null, versao: number) =>
    alterarCampoVinculo(v.id, c, valor, versao).then((r) => ({ versao: r.vinculos.find((x) => x.id === v.id)?.versao ?? versao + 1 }));
  const campo = (c: CampoVinculo, rotulo: string, valor: string | null, extra: Partial<Parameters<typeof CampoSimples>[0]> = {}) => (
    <CampoSimples
      key={c}
      pessoa={p}
      campo={c}
      rotulo={rotulo}
      podeEditar={editavel}
      valor={valor}
      versao={v.versao}
      salvar={(t, versao) => gravar(c, valorDoTexto(extra.tipo ?? "texto", t), versao)}
      {...extra}
    />
  );
  const c = v.contribuicao;
  const cargo = vigente(v.cargo, ref);
  return (
    <>
      {campo("inicio_atividades", "Início das atividades", v.inicio_atividades ?? null, { tipo: "data", formatar: (d) => formatarData(d), vazio: "Igual à admissão" })}
      {campo("primeiro_emprego", "Primeiro emprego", sn(v.primeiro_emprego), { tipo: "simnao" })}
      {campo("codigo_contabilidade", "Código na contabilidade", v.codigo_contabilidade ?? null, {
        formatar: (t) => <span className="font-mono">{t}</span>,
      })}
      {campo("especialidade", "Especialidade", v.especialidade ?? null, { vazio: "Adicionar (opcional)" })}
      {cargo?.cargo_confianca != null && (
        <Linha rotulo="Cargo de confiança">
          <span className="flex flex-wrap items-baseline gap-x-2">
            {cargo.cargo_confianca ? "Sim" : "Não"}
            <span className="text-sm text-texto-fraco">muda junto com o cargo</span>
          </span>
        </Linha>
      )}
      <CampoVigencia
        rotulo="Departamento"
        campo="departamento"
        versao={v.versoes.departamento}
        vinculoId={v.id}
        pessoaId={p.id}
        podeEditar={editavel}
        padrao="proximo_mes"
        atual={dep ? { valor: dep.valor.id, rotulo: dep.valor.nome } : null}
        desde={dep?.inicio ?? null}
        agendadas={agDep}
        opcoes={(departamentos ?? []).filter((d) => d.ativo || d.id === dep?.valor.id).map((d) => ({ valor: d.id, rotulo: d.nome }))}
      />
      {p.visivel.pessoal && (
        <>
          {campo("sindicato_id", "Sindicato", v.sindicato?.id ?? null, {
            tipo: "lista",
            opcoes: [
              ...(sindicatos ?? []).filter((s) => s.ativo || s.id === v.sindicato?.id).map((s) => ({ valor: s.id, rotulo: s.nome })),
              ...(v.sindicato && !(sindicatos ?? []).some((s) => s.id === v.sindicato!.id) ? [{ valor: v.sindicato.id, rotulo: v.sindicato.nome }] : []),
            ],
          })}
          {campo("contribuicao_situacao", "Contribuição sindical", c?.situacao ?? null, { tipo: "lista", opcoes: opcoesDe(ROTULO_CONTRIBUICAO) })}
          {c && c.situacao === "autorizada" && (
            <>
              {campo("contribuicao_valor_centavos", "Valor da contribuição", c.valor_centavos == null ? null : String(c.valor_centavos), {
                formatar: (t) => formatarReais(Number(t)),
                vazio: "Adicionar (opcional)",
                salvar: (t, versao) => {
                  const centavos = t == null ? null : lerReais(t);
                  if (t != null && centavos == null) return Promise.reject(new Error("Valor inválido. Use, por exemplo, 25,00."));
                  return gravar("contribuicao_valor_centavos", centavos, versao);
                },
              })}
              {campo("contribuicao_percentual", "Percentual", c.percentual == null ? null : String(c.percentual), {
                formatar: (t) => `${(Number(t) / 100).toLocaleString("pt-BR", { maximumFractionDigits: 2 })}%`,
                vazio: "Adicionar (opcional)",
                salvar: (t, versao) => {
                  const n = t == null ? null : Number(t.replace("%", "").replace(",", ".").trim());
                  if (n != null && !(n >= 0 && n <= 100)) return Promise.reject(new Error("Use um percentual de 0 a 100."));
                  return gravar("contribuicao_percentual", n == null ? null : Math.round(n * 100), versao);
                },
              })}
            </>
          )}
          {c && c.situacao !== "nao_informado" && campo("contribuicao_observacao", "Observação da contribuição", c.observacao ?? null)}
        </>
      )}
      {p.visivel.saude && campo("aso_data", "Exame admissional (ASO)", v.aso_data ?? null, { tipo: "data", formatar: (d) => formatarData(d) })}
    </>
  );
}

/** Período de experiência com as prorrogações. Limites legais não são impostos aqui [PENDENTE, D29]. */
export function ExperienciaDoVinculo({ p, v, podeEditar }: { p: PerfilCompleto; v: VinculoCompleto; podeEditar: boolean }) {
  const [definindo, setDefinindo] = useState(false);
  const [prorrogando, setProrrogando] = useState(false);
  const hj = hoje();
  if (v.tipo === "externo_extra") return null;
  const e = v.experiencia;
  const editavel = podeEditar && v.encerramento == null && !v.encerramento_desconhecido;
  return (
    <section aria-label="Período de experiência" className="flex flex-col gap-2 rounded-2xl bg-texto/4 p-4">
      <div className="flex flex-wrap items-center gap-2">
        <Hourglass aria-hidden className="size-4 text-texto-suave" />
        <h3 className="font-semibold">Período de experiência</h3>
        {e && <SituacaoExperiencia e={e} hj={hj} />}
        <span className="ml-auto">
          {editavel && !e && v.inicio && <BotaoAdicionar onClick={() => setDefinindo(true)}>Registrar experiência</BotaoAdicionar>}
          {editavel && e && (
            <Botao variante="secundaria" tamanho="pequeno" onClick={() => setProrrogando(true)}>
              <CalendarPlus aria-hidden className="size-4" />
              Prorrogar
            </Botao>
          )}
        </span>
      </div>
      {!e ? (
        <Vazio>Sem período de experiência registrado.</Vazio>
      ) : (
        <dl className="flex flex-col">
          <Linha rotulo="Início">
            <span className="tabular-nums">{formatarData(e.inicio)}</span>
          </Linha>
          <Linha rotulo="Duração">{e.duracao_dias} dias</Linha>
          <Linha rotulo="Término previsto">
            <span className={cn("tabular-nums", e.prorrogacoes.length > 0 && "text-texto-fraco line-through")}>{formatarData(e.termino)}</span>
          </Linha>
          {e.prorrogacoes.map((pr, i) => (
            <Linha key={pr.id} rotulo={`${i + 1}ª prorrogação`}>
              <span className="flex items-center gap-2">
                <span className="flex flex-1 flex-col">
                  <span>
                    até <span className="font-medium tabular-nums">{formatarData(pr.novo_termino)}</span>
                    <span className="text-sm text-texto-fraco tabular-nums"> · registrada em {formatarDataCurta(pr.data_prorrogacao)}</span>
                  </span>
                  {pr.observacao && <span className="text-sm text-texto-suave">{pr.observacao}</span>}
                </span>
                {editavel && i === e.prorrogacoes.length - 1 && (
                  <Excluir
                    rotulo={`Excluir a ${i + 1}ª prorrogação`}
                    titulo="Excluir prorrogação"
                    descricao={`O término volta a ser ${formatarData(e.prorrogacoes[i - 1]?.novo_termino ?? e.termino)}.`}
                    pessoaId={p.id}
                    excluir={() => excluirProrrogacao(pr.id)}
                    sucesso="Prorrogação excluída."
                  />
                )}
              </span>
            </Linha>
          ))}
          <Calculado
            rotulo="Término vigente"
            valor={<span className="font-medium tabular-nums">{formatarData(e.termino_atual)}</span>}
            explicacao={
              e.prorrogacoes.length
                ? "A data da última prorrogação."
                : `Início (${formatarData(e.inicio)}) mais ${e.duracao_dias} dias, contando o primeiro dia.`
            }
          />
          {e.observacao && <Linha rotulo="Observação">{e.observacao}</Linha>}
        </dl>
      )}
      <p className="text-xs text-texto-fraco">O ZERIS registra o que a casa informa: não impõe limite de duração nem de prorrogações.</p>
      {v.inicio && <DefinirExperiencia aberto={definindo} aoFechar={() => setDefinindo(false)} pessoaId={p.id} vinculoId={v.id} inicio={v.inicio} />}
      {e && <Prorrogar aberto={prorrogando} aoFechar={() => setProrrogando(false)} pessoaId={p.id} vinculoId={v.id} e={e} />}
    </section>
  );
}

function SituacaoExperiencia({ e, hj }: { e: Experiencia; hj: string }) {
  const faltam = diasEntre(hj, e.termino_atual);
  if (faltam < 0) return <span className="rounded-full bg-texto/8 px-2 py-0.5 text-xs font-medium text-texto-suave">Encerrada</span>;
  return (
    <span className={cn("rounded-full px-2 py-0.5 text-xs font-medium", faltam <= 15 ? "bg-aviso-fundo text-aviso" : "bg-info-fundo text-info")}>
      {faltam === 0 ? "Termina hoje" : `Termina em ${faltam} ${faltam === 1 ? "dia" : "dias"}`}
    </span>
  );
}

function DefinirExperiencia({ aberto, aoFechar, pessoaId, vinculoId, inicio }: { aberto: boolean; aoFechar: () => void; pessoaId: string; vinculoId: string; inicio: string }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [data, setData] = useState(inicio);
  const [dias, setDias] = useState("45");
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);
  const n = Number(dias);
  const valido = Number.isInteger(n) && n > 0;
  return (
    <Dialogo aberto={aberto} aoFechar={aoFechar} titulo="Registrar período de experiência" className="md:w-md">
      <form
        noValidate
        onSubmit={(ev) => {
          ev.preventDefault();
          if (!valido) return setErro("Informe a duração em dias.");
          setSalvando(true);
          definirExperiencia(vinculoId, { inicio: data, duracao_dias: n })
            .then(() => {
              void qc.invalidateQueries({ queryKey: chavesPessoas.perfil(pessoaId) });
              aoFechar();
              avisar("Experiência registrada.");
            })
            .catch((e: unknown) => setErro(mensagemDeErro(e)))
            .finally(() => setSalvando(false));
        }}
        className="flex flex-col gap-4"
      >
        <CampoData rotulo="Início" valor={data} aoMudar={setData} />
        <Campo rotulo="Duração (dias)" inputMode="numeric" autoComplete="off" value={dias} onChange={(ev) => setDias(ev.target.value.replace(/\D/g, ""))} />
        {valido && (
          <p className="text-sm text-texto-suave">
            Término previsto: <span className="font-medium text-texto tabular-nums">{formatarData(somarDias(data, n - 1))}</span>
          </p>
        )}
        {erro && <Aviso tom="perigo">{erro}</Aviso>}
        <div className="flex justify-end gap-2">
          <Botao variante="fantasma" onClick={aoFechar}>
            Cancelar
          </Botao>
          <Botao type="submit" carregando={salvando}>
            Registrar
          </Botao>
        </div>
      </form>
    </Dialogo>
  );
}

function Prorrogar({
  aberto,
  aoFechar,
  pessoaId,
  vinculoId,
  e,
}: {
  aberto: boolean;
  aoFechar: () => void;
  pessoaId: string;
  vinculoId: string;
  e: Experiencia;
}) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const hj = hoje();
  const [novo, setNovo] = useState(somarDias(e.termino_atual, e.duracao_dias));
  const [data, setData] = useState(hj);
  const [obs, setObs] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);
  const [chave, setChave] = useState(() => crypto.randomUUID());
  return (
    <Dialogo aberto={aberto} aoFechar={aoFechar} titulo="Prorrogar experiência" className="md:w-md">
      <form
        noValidate
        onSubmit={(ev) => {
          ev.preventDefault();
          if (novo <= e.termino_atual) return setErro(`O novo término precisa ser depois de ${formatarData(e.termino_atual)}.`);
          setSalvando(true);
          prorrogar(vinculoId, { novo_termino: novo, data_prorrogacao: data, observacao: obs.trim() || null }, chave)
            .then(() => {
              setChave(crypto.randomUUID());
              void qc.invalidateQueries({ queryKey: chavesPessoas.perfil(pessoaId) });
              aoFechar();
              avisar(`Experiência prorrogada até ${formatarData(novo)}.`);
            })
            .catch((x: unknown) => setErro(mensagemDeErro(x)))
            .finally(() => setSalvando(false));
        }}
        className="flex flex-col gap-4"
      >
        <p className="text-sm text-texto-suave">
          Termina hoje em <span className="font-medium text-texto tabular-nums">{formatarData(e.termino_atual)}</span>.
        </p>
        <CampoData rotulo="Novo término" valor={novo} aoMudar={setNovo} />
        <CampoData rotulo="Data da prorrogação" valor={data} aoMudar={setData} atalhos={[{ rotulo: "Hoje", data: hj }]} />
        <Campo rotulo="Observação (opcional)" autoComplete="off" value={obs} onChange={(ev) => setObs(ev.target.value)} />
        {erro && <Aviso tom="perigo">{erro}</Aviso>}
        <div className="flex justify-end gap-2">
          <Botao variante="fantasma" onClick={aoFechar}>
            Cancelar
          </Botao>
          <Botao type="submit" carregando={salvando}>
            Prorrogar
          </Botao>
        </div>
      </form>
    </Dialogo>
  );
}
