// "Adicionar período": lança de uma vez um valor que já valeu entre duas datas (cargo, escala, departamento, salário
// individual), sem a sequência correção + mudança. A prévia mostra como a linha do tempo fica antes de salvar.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Plus } from "lucide-react";
import { useMemo, useState } from "react";
import { eErroApi } from "@/api/cliente";
import { consultaDepartamentos, type PerfilCompleto } from "@/api/ficha";
import {
  chavesPessoas,
  consultaCargos,
  consultaEquipes,
  lancarPeriodo,
  ROTULO_ESCALA,
  ROTULO_TURNO,
  type SerieComPeriodo,
  type TipoEscala,
  type Turno,
} from "@/api/pessoas";
import { escalaDeOpcao, formatarReais, lerReais, opcaoDeEscala } from "@/componentes/pessoas/edicao";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Segmentos } from "@/componentes/ui/segmentos";
import { Seletor } from "@/componentes/ui/seletor";
import { formatarDataCurta, hoje, somarDias } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { aplicarPeriodo, type LinhaPeriodo } from "@/lib/periodo";
import { cn } from "@/lib/utils";

type Vinculo = PerfilCompleto["vinculos"][number];

const TITULO: Record<SerieComPeriodo, string> = { cargo: "Cargo", escala: "Escala", departamento: "Departamento", salario: "Salário individual" };

type TextoEscala = { tipo: TipoEscala; equipe?: { id: string; codigo: string } | null; turno?: Turno | null };
const textoDaEscala = (e: TextoEscala) =>
  e.equipe ? `${e.equipe.codigo} · ${ROTULO_ESCALA[e.tipo]}` : e.turno ? `${ROTULO_ESCALA[e.tipo]} · ${ROTULO_TURNO[e.turno]}` : ROTULO_ESCALA[e.tipo];

/** As linhas da série como a prévia as entende. */
function linhasDe(v: Vinculo, serie: SerieComPeriodo): LinhaPeriodo[] {
  if (serie === "cargo") return v.cargo.map((x) => ({ id: x.id, chave: x.valor.id, texto: x.valor.nome, inicio: x.inicio ?? null, fim: x.fim ?? null }));
  if (serie === "departamento") return v.departamento.map((x) => ({ id: x.id, chave: x.valor.id, texto: x.valor.nome, inicio: x.inicio ?? null, fim: x.fim ?? null }));
  if (serie === "escala")
    return v.escala.map((x) => ({ id: x.id, chave: opcaoDeEscala(x.valor), texto: textoDaEscala(x.valor), inicio: x.inicio ?? null, fim: x.fim ?? null }));
  return v.salario_excecao.map((x) => ({ id: x.id, chave: String(x.valor_centavos), texto: formatarReais(x.valor_centavos), inicio: x.inicio ?? null, fim: x.fim ?? null }));
}

/** "+ Adicionar período" ao lado do título de uma trilha. */
export function AdicionarPeriodo({ p, v, serie }: { p: PerfilCompleto; v: Vinculo; serie: SerieComPeriodo }) {
  const [aberto, setAberto] = useState(false);
  return (
    <>
      <button
        type="button"
        onClick={() => setAberto(true)}
        aria-label={`Adicionar período de ${TITULO[serie].toLocaleLowerCase("pt-BR")}`}
        className="inline-flex h-6 items-center gap-1 rounded-full px-2 text-xs font-semibold text-texto-suave transition-colors hover:bg-texto/8 hover:text-texto"
      >
        <Plus aria-hidden className="size-3" />
        Adicionar período
      </button>
      <Dialogo aberto={aberto} aoFechar={() => setAberto(false)} titulo={`Período · ${TITULO[serie]}`} className="md:w-xl">
        {aberto && <FormPeriodo p={p} v={v} serie={serie} aoFechar={() => setAberto(false)} />}
      </Dialogo>
    </>
  );
}

function FormPeriodo({ p, v, serie, aoFechar }: { p: PerfilCompleto; v: Vinculo; serie: SerieComPeriodo; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const { data: cargos } = useQuery(consultaCargos);
  const { data: equipes } = useQuery(consultaEquipes);
  const { data: departamentos } = useQuery(consultaDepartamentos);
  const [valor, setValor] = useState("");
  const [inicio, setInicio] = useState<string>(v.inicio ?? hoje());
  const [temFim, setTemFim] = useState(false);
  const [ultimo, setUltimo] = useState<string>(hoje());
  const [motivo, setMotivo] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);

  const opcoes = useMemo(() => {
    if (serie === "cargo") return (cargos ?? []).filter((c) => c.ativo).map((c) => ({ valor: c.id, rotulo: c.nome }));
    if (serie === "departamento") return (departamentos ?? []).filter((d) => d.ativo).map((d) => ({ valor: d.id, rotulo: d.nome }));
    if (serie === "escala")
      return [
        ...(equipes ?? []).filter((e) => e.ativa).map((e) => ({ valor: `equipe:${e.id}`, rotulo: e.codigo, descricao: `Plantão 12x36 · ${ROTULO_TURNO[e.turno]}` })),
        { valor: "expediente_5x2:", rotulo: "Expediente", descricao: "5x2" },
        { valor: "jornada_programada:", rotulo: ROTULO_ESCALA.jornada_programada, descricao: "Dias e horários combinados" },
      ];
    return undefined;
  }, [serie, cargos, equipes, departamentos]);

  const centavos = serie === "salario" && valor.trim() !== "" ? lerReais(valor) : null;
  const valorLido = serie === "salario" ? (valor.trim() === "" ? { chave: "", texto: "" } : centavos != null ? { chave: String(centavos), texto: formatarReais(centavos) } : null) : valor ? { chave: valor, texto: opcoes?.find((o) => o.valor === valor)?.rotulo ?? valor } : null;
  const fimValido = !temFim || ultimo >= inicio;
  const previa = useMemo(
    () => (valorLido && fimValido ? aplicarPeriodo(linhasDe(v, serie), { inicio, ultimoDia: temFim ? ultimo : null, valor: valorLido.chave ? valorLido : null }) : null),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [v, serie, inicio, temFim, ultimo, valorLido?.chave, valorLido?.texto, fimValido],
  );

  async function salvar() {
    if (serie !== "salario" && !valor) return setErro("Escolha o valor.");
    if (serie === "salario" && valor.trim() !== "" && centavos == null) return setErro("Valor inválido. Use, por exemplo, 2.450,00.");
    if (!fimValido) return setErro("O fim não pode ser antes do início.");
    if (serie === "salario" && !motivo.trim()) return setErro("Informe o motivo.");
    const comum = { inicio, ...(temFim ? { fim: ultimo } : {}), motivo: motivo.trim() || null, versao: v.versoes[serie] };
    setSalvando(true);
    setErro(null);
    try {
      const perfil =
        serie === "cargo"
          ? await lancarPeriodo(v.id, "cargo", { ...comum, valor })
          : serie === "escala"
            ? await lancarPeriodo(v.id, "escala", { ...comum, valor: escalaDeOpcao(valor) })
            : serie === "departamento"
              ? await lancarPeriodo(v.id, "departamento", { ...comum, valor })
              : await lancarPeriodo(v.id, "salario", { ...comum, valor: centavos });
      qc.setQueryData(chavesPessoas.perfil(p.id), perfil);
      void qc.invalidateQueries({ queryKey: ["pessoas", "lista"] });
      avisar("Período salvo.");
      aoFechar();
    } catch (e) {
      if (eErroApi(e, 409)) void qc.invalidateQueries({ queryKey: chavesPessoas.perfil(p.id) });
      setErro(mensagemDeErro(e));
    } finally {
      setSalvando(false);
    }
  }

  return (
    <form
      noValidate
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        void salvar();
      }}
    >
      {opcoes ? (
        <Seletor rotulo={TITULO[serie]} opcoes={[{ valor: "", rotulo: "Escolher" }, ...opcoes]} valor={valor} aoMudar={setValor} />
      ) : (
        <Campo rotulo="Valor (R$)" inputMode="decimal" autoComplete="off" placeholder="0,00" value={valor} onChange={(e) => setValor(e.target.value)} />
      )}
      <div className="grid gap-4 sm:grid-cols-2">
        <CampoData rotulo="Início" valor={inicio} aoMudar={setInicio} />
        <div className="flex flex-col gap-2">
          <Segmentos
            rotulo="Fim"
            opcoes={[
              { valor: "hoje", rotulo: "Até hoje" },
              { valor: "data", rotulo: "Até a data" },
            ]}
            valor={temFim ? "data" : "hoje"}
            aoMudar={(x) => setTemFim(x === "data")}
            className="w-full"
          />
          {temFim && <CampoData rotulo="Último dia" valor={ultimo} aoMudar={setUltimo} erro={fimValido ? null : "Antes do início."} />}
        </div>
      </div>
      {serie === "salario" && <Campo rotulo="Motivo" value={motivo} autoComplete="off" onChange={(e) => setMotivo(e.target.value)} />}
      {previa && (
        <ol aria-label="Como fica" className="flex flex-col gap-1.5 border-l-2 border-texto/10 pl-4">
          {[...previa].reverse().map((l) => (
            <li key={l.id} className="relative flex flex-wrap items-baseline gap-x-2">
              <span aria-hidden className={cn("absolute top-2 -left-5.25 size-2 rounded-full", l.novo ? "bg-primaria" : "bg-texto/25")} />
              <span className={l.novo ? "font-medium" : "text-texto-suave"}>{l.texto}</span>
              <span className="text-xs text-texto-fraco tabular-nums">
                {l.inicio ? formatarDataCurta(l.inicio) : "a confirmar"} – {l.fim ? formatarDataCurta(somarDias(l.fim, -1)) : "hoje"}
              </span>
            </li>
          ))}
        </ol>
      )}
      {erro && <Aviso tom="perigo">{erro}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao type="submit" carregando={salvando}>
          Salvar
        </Botao>
      </div>
    </form>
  );
}
