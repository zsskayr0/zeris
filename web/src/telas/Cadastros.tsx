// Configurações › Instituição: cadastros de cargos (salário por vigência) e equipes de plantão (âncora por vigência).
// Qualquer papel lê; só a Direção grava (o servidor recusa com 403 e a tela mostra a recusa).
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { CalendarClock, ChevronRight, CircleCheck, CircleMinus, Plus, UserRoundX } from "lucide-react";
import { type ReactNode, useId, useState } from "react";
import { eErroApi } from "@/api/cliente";
import {
  alterarCargo,
  alterarEquipe,
  type Cargo,
  chavesPessoas,
  consultaCargos,
  consultaEquipes,
  consultaPessoas,
  criarCargo,
  criarEquipe,
  type Equipe,
  mudarAncora,
  mudarSalarioCargo,
  ROTULO_TURNO,
  type TipoAlteracao,
  type Turno,
} from "@/api/pessoas";
import { definirLider } from "@/api/escala";
import { Cabecalho } from "@/componentes/config/pecas";
import { formatarReais, lerReais } from "@/componentes/pessoas/edicao";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Interruptor } from "@/componentes/ui/interruptor";
import { type Filtro, ItemLista, Lista } from "@/componentes/ui/lista";
import { Segmentos } from "@/componentes/ui/segmentos";
import { type OpcaoSeletor, Seletor } from "@/componentes/ui/seletor";
import { ancoraDe } from "@/lib/busca-config";
import { formatarData, formatarDataCurta, hoje, primeiroDoMes, primeiroDoProximoMes, somarDias } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";

const HORA = /^([01]\d|2[0-3]):[0-5]\d$/;

export function Situacao({ ativo, feminino = false }: { ativo: boolean; feminino?: boolean }) {
  const Icone = ativo ? CircleCheck : CircleMinus;
  return (
    <span className={cn("inline-flex items-center gap-1.5 text-sm", ativo ? "text-sucesso" : "text-texto-suave")}>
      <Icone aria-hidden className="size-4" />
      {ativo ? (feminino ? "Ativa" : "Ativo") : feminino ? "Desativada" : "Desativado"}
    </span>
  );
}

export function Grupo({ titulo, children }: { titulo: string; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id} data-config={ancoraDe(titulo)} className="flex flex-col gap-2">
      <h3 id={id} className="text-xs font-semibold tracking-wide text-texto-fraco uppercase">
        {titulo}
      </h3>
      <div className="rounded-2xl border border-borda bg-superficie p-2">{children}</div>
    </section>
  );
}

/** Recusa de leitura (raro: listas abertas a todos) ou erro de rede. */
export function ErroLista({ erro }: { erro: unknown }) {
  return <Aviso tom="perigo">{mensagemDeErro(erro)}</Aviso>;
}

const atalhosData = (hj: string) => [
  { rotulo: "Hoje", data: hj },
  { rotulo: "1º do mês", data: primeiroDoMes(hj) },
  { rotulo: "1º do próximo mês", data: primeiroDoProximoMes(hj) },
];

/** Trilha das vigências de um cadastro: da mais nova à mais antiga; `fim` é o 1º dia fora (mostra a véspera). */
function Trilha({ itens }: { itens: Array<{ id: string; inicio: string; fim?: string | null; texto: string }> }) {
  const hj = hoje();
  if (itens.length === 0) return <p className="text-sm text-texto-fraco">Nenhum valor registrado.</p>;
  return (
    <ol className="flex flex-col gap-1.5 border-l-2 border-texto/10 pl-4">
      {[...itens].reverse().map((x) => {
        const vigente = x.inicio <= hj && (x.fim == null || hj < x.fim);
        const agendada = x.inicio > hj;
        return (
          <li key={x.id} className="relative flex flex-wrap items-baseline gap-x-2">
            <span
              aria-hidden
              className={cn("absolute top-2 -left-5.25 size-2 rounded-full", vigente ? "bg-primaria" : agendada ? "bg-info" : "bg-texto/25")}
            />
            <span className={vigente ? "font-medium tabular-nums" : "text-texto-suave tabular-nums"}>{x.texto}</span>
            <span className="text-xs text-texto-fraco tabular-nums">
              {formatarDataCurta(x.inicio)} – {x.fim ? formatarDataCurta(somarDias(x.fim, -1)) : "hoje"}
              {agendada && " · agendada"}
            </span>
          </li>
        );
      })}
    </ol>
  );
}

type CorpoVigencia<V> = { valor: V; a_partir_de: string; tipo: TipoAlteracao; motivo: string | null; versao: string };

/**
 * Mudança ou correção de um valor com vigência (salário do cargo, âncora da equipe): o mesmo balão do perfil, em linha.
 * `ler` converte o texto digitado (ou `null` = inválido).
 */
function AlterarPorData<V>({
  rotuloNovo,
  rotuloSalvar,
  tipoValor,
  opcoes = [],
  versao,
  ler,
  motivoNaCorrecao,
  salvar,
  aoConcluir,
}: {
  rotuloNovo: string;
  rotuloSalvar: string;
  tipoValor: "reais" | "data" | "pessoa";
  /** Só em `pessoa`: as escolhas do seletor. */
  opcoes?: readonly OpcaoSeletor<string>[];
  versao: string;
  ler: (texto: string) => V | null;
  motivoNaCorrecao: boolean;
  salvar: (c: CorpoVigencia<V>) => Promise<unknown>;
  aoConcluir: (c: CorpoVigencia<V>) => void;
}) {
  const hj = hoje();
  const [texto, setTexto] = useState(tipoValor === "data" ? hj : "");
  const [data, setData] = useState(primeiroDoProximoMes(hj));
  const [tipo, setTipo] = useState<TipoAlteracao>("mudanca");
  const [motivo, setMotivo] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);
  const exigeMotivo = motivoNaCorrecao && tipo === "correcao";

  async function enviar() {
    const valor = ler(texto);
    if (valor === null)
      return setErro(tipoValor === "reais" ? "Valor inválido. Use, por exemplo, 2.450,00." : tipoValor === "pessoa" ? "Escolha uma pessoa." : "Data inválida.");
    if (exigeMotivo && !motivo.trim()) return setErro("Informe o motivo da correção.");
    const corpo = { valor, a_partir_de: data, tipo, motivo: motivo.trim() || null, versao };
    setSalvando(true);
    setErro(null);
    try {
      await salvar(corpo);
      aoConcluir(corpo);
    } catch (e) {
      setErro(mensagemDeErro(e));
    } finally {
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
      className="flex flex-col gap-3 rounded-2xl bg-texto/4 p-3"
    >
      {tipoValor === "reais" ? (
        <Campo rotulo={rotuloNovo} inputMode="decimal" autoComplete="off" placeholder="0,00" value={texto} onChange={(e) => setTexto(e.target.value)} />
      ) : tipoValor === "pessoa" ? (
        <Seletor rotulo={rotuloNovo} opcoes={opcoes} valor={texto} aoMudar={setTexto} busca />
      ) : (
        <CampoData rotulo={rotuloNovo} valor={texto} aoMudar={setTexto} />
      )}
      <CampoData rotulo="A partir de" valor={data} aoMudar={setData} atalhos={atalhosData(hj)} />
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
          {tipo === "mudanca" ? `O anterior valeu até ${formatarData(somarDias(data, -1))}.` : "O valor vigente nessa data é trocado no lugar."}
        </p>
      </div>
      {tipo === "mudanca" && data > hj && (
        <p className="flex items-center gap-2 rounded-xl bg-info-fundo px-3 py-2 text-sm text-info">
          <CalendarClock aria-hidden className="size-4 shrink-0" />
          <span className="text-texto">Fica agendada: até lá, vale o atual.</span>
        </p>
      )}
      <Campo rotulo={exigeMotivo ? "Motivo" : "Motivo (opcional)"} autoComplete="off" value={motivo} onChange={(e) => setMotivo(e.target.value)} />
      {erro && <Aviso tom="perigo">{erro}</Aviso>}
      <div className="flex justify-end">
        <Botao type="submit" tamanho="pequeno" carregando={salvando}>
          {rotuloSalvar}
        </Botao>
      </div>
    </form>
  );
}

// =============================================================================================
// Cargos
// =============================================================================================

const FILTROS_CARGO: Filtro<Cargo>[] = [
  { id: "ativos", rotulo: "Ativos", aceita: (c) => c.ativo },
  { id: "desativados", rotulo: "Desativados", aceita: (c) => !c.ativo },
];

function proximoReajuste<L extends { inicio: string }>(linhas: L[]): L | undefined {
  const hj = hoje();
  return linhas.filter((l) => l.inicio > hj).sort((a, b) => a.inicio.localeCompare(b.inicio))[0];
}

/** Configurações › Cargos: nome, se aparece nas escolhas novas e a tabela de salário por vigência. */
export function TelaCargos() {
  const cargos = useQuery(consultaCargos);
  const [novo, setNovo] = useState(false);
  const [aberto, setAberto] = useState<string | null>(null);
  const cargo = cargos.data?.find((c) => c.id === aberto) ?? null;

  return (
    <div className="flex flex-col gap-6">
      <Cabecalho titulo="Cargos">
        <Botao tamanho="pequeno" onClick={() => setNovo(true)}>
          <Plus aria-hidden className="size-3.5" />
          Novo cargo
        </Botao>
      </Cabecalho>
      {cargos.isError ? (
        <ErroLista erro={cargos.error} />
      ) : (
        <Grupo titulo="Cargos da instituição">
          <Lista
            rotulo="Cargos"
            itens={cargos.data}
            carregando={cargos.isPending}
            chave={(c) => c.id}
            textoBusca={(c) => c.nome}
            filtros={FILTROS_CARGO}
            vazio={<p>Nenhum cargo ainda. Comece por “Novo cargo”.</p>}
          >
            {(c) => {
              const prox = proximoReajuste(c.salarios);
              return (
                <button
                  type="button"
                  onClick={() => setAberto(c.id)}
                  aria-label={`Editar ${c.nome}`}
                  className="w-full rounded-2xl text-left transition-transform duration-200 ease-mola active:scale-99"
                >
                  <ItemLista
                    titulo={c.nome}
                    detalhe={
                      <>
                        {c.salario_centavos != null ? formatarReais(c.salario_centavos) : "Sem salário na tabela"}
                        {prox && ` · reajuste para ${formatarReais(prox.valor_centavos)} em ${formatarDataCurta(prox.inicio)}`}
                        {" · "}
                        {c.em_uso === 1 ? "1 vínculo" : `${c.em_uso} vínculos`}
                      </>
                    }
                    fim={
                      <>
                        <span className="max-sm:hidden">
                          <Situacao ativo={c.ativo} />
                        </span>
                        <ChevronRight aria-hidden className="size-5 shrink-0 text-texto-fraco" />
                      </>
                    }
                  />
                </button>
              );
            }}
          </Lista>
        </Grupo>
      )}
      <NovoCargo aberto={novo} aoFechar={() => setNovo(false)} />
      <Dialogo aberto={cargo !== null} aoFechar={() => setAberto(null)} titulo={cargo?.nome ?? ""} descricao="Cargo" className="md:w-lg">
        {cargo && <EditarCargo cargo={cargo} />}
      </Dialogo>
    </div>
  );
}

function NovoCargo({ aberto, aoFechar }: { aberto: boolean; aoFechar: () => void }) {
  return (
    <Dialogo aberto={aberto} aoFechar={aoFechar} titulo="Novo cargo" className="md:w-lg">
      {aberto && <FormNovoCargo aoFechar={aoFechar} />}
    </Dialogo>
  );
}

function FormNovoCargo({ aoFechar }: { aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [nome, setNome] = useState("");
  const [salario, setSalario] = useState("");
  const [desde, setDesde] = useState(primeiroDoMes(hoje()));
  const [erros, setErros] = useState<{ nome?: string; salario?: string; geral?: string }>({});
  const [salvando, setSalvando] = useState(false);

  async function enviar() {
    const e: typeof erros = {};
    if (!nome.trim()) e.nome = "Informe o nome do cargo.";
    const centavos = salario.trim() ? lerReais(salario) : null;
    if (salario.trim() && centavos === null) e.salario = "Valor inválido. Use, por exemplo, 2.450,00.";
    setErros(e);
    if (Object.keys(e).length) return;
    setSalvando(true);
    try {
      await criarCargo({ nome: nome.trim(), salario_centavos: centavos, a_partir_de: centavos === null ? null : desde });
      void qc.invalidateQueries({ queryKey: chavesPessoas.cargos });
      aoFechar();
      avisar("Cargo criado.");
    } catch (x) {
      if (eErroApi(x, 409, "cargo_existente")) setErros({ nome: "Já existe um cargo com este nome." });
      else setErros({ geral: mensagemDeErro(x) ?? undefined });
    } finally {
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
      <Campo rotulo="Nome" data-autofocus autoComplete="off" value={nome} erro={erros.nome} onChange={(e) => setNome(e.target.value)} />
      <div className="grid gap-4 sm:grid-cols-2">
        <Campo
          rotulo="Salário (opcional)"
          inputMode="decimal"
          autoComplete="off"
          placeholder="0,00"
          value={salario}
          erro={erros.salario}
          onChange={(e) => setSalario(e.target.value)}
        />
        {salario.trim() && <CampoData rotulo="Vale a partir de" valor={desde} aoMudar={setDesde} atalhos={atalhosData(hoje())} />}
      </div>
      {erros.geral && <Aviso tom="perigo">{erros.geral}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao type="submit" carregando={salvando}>
          Criar cargo
        </Botao>
      </div>
    </form>
  );
}

function EditarCargo({ cargo }: { cargo: Cargo }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [nome, setNome] = useState(cargo.nome);
  const [erro, setErro] = useState<string | null>(null);
  const [reajustando, setReajustando] = useState(false);
  const atualizar = (c: Cargo) => {
    qc.setQueryData<Cargo[]>(chavesPessoas.cargos, (l) => l?.map((x) => (x.id === c.id ? c : x)));
    // O nome do cargo aparece nas pessoas.
    void qc.invalidateQueries({ queryKey: chavesPessoas.todas });
  };

  async function gravar(a: { nome?: string; ativo?: boolean }) {
    setErro(null);
    try {
      atualizar(await alterarCargo(cargo.id, a));
      avisar(a.ativo === undefined ? "Nome salvo." : a.ativo ? "Cargo reativado." : "Cargo desativado.");
    } catch (x) {
      setErro(eErroApi(x, 409, "cargo_existente") ? "Já existe um cargo com este nome." : mensagemDeErro(x));
    }
  }

  return (
    <div className="flex flex-col gap-5">
      <form
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          if (nome.trim() && nome.trim() !== cargo.nome) void gravar({ nome: nome.trim() });
        }}
        className="flex items-end gap-2"
      >
        <div className="min-w-0 flex-1">
          <Campo rotulo="Nome" autoComplete="off" value={nome} onChange={(e) => setNome(e.target.value)} />
        </div>
        <Botao type="submit" variante="secundaria" className="h-11" disabled={!nome.trim() || nome.trim() === cargo.nome}>
          Salvar
        </Botao>
      </form>
      <label className="flex items-center justify-between gap-3">
        <span className="flex flex-col">
          <span className="font-medium">Ativo</span>
          <span className="text-sm text-texto-suave">Desativado, some das escolhas novas; quem já tem o cargo continua com ele.</span>
        </span>
        <Interruptor rotulo="Ativo" ligado={cargo.ativo} aoMudar={(ativo) => void gravar({ ativo })} />
      </label>
      {erro && <Aviso tom="perigo">{erro}</Aviso>}
      <div className="flex flex-col gap-3">
        <div className="flex items-center justify-between gap-2">
          <h3 className="text-xs font-semibold tracking-wide text-texto-fraco uppercase">Salário por vigência</h3>
          {!reajustando && (
            <Botao variante="secundaria" tamanho="pequeno" onClick={() => setReajustando(true)}>
              Reajustar
            </Botao>
          )}
        </div>
        <Trilha itens={cargo.salarios.map((l) => ({ ...l, texto: formatarReais(l.valor_centavos) }))} />
        {reajustando && (
          <AlterarPorData<number>
            rotuloNovo="Novo salário (R$)"
            rotuloSalvar="Salvar reajuste"
            tipoValor="reais"
            versao={cargo.versao_salarios}
            ler={lerReais}
            motivoNaCorrecao
            salvar={(c) => mudarSalarioCargo(cargo.id, c).then(atualizar)}
            aoConcluir={(c) => {
              setReajustando(false);
              avisar(
                c.tipo === "correcao"
                  ? "Salário corrigido."
                  : c.a_partir_de > hoje()
                    ? `Reajuste agendado para ${formatarData(c.a_partir_de)}.`
                    : `Salário alterado a partir de ${formatarData(c.a_partir_de)}.`,
              );
            }}
          />
        )}
      </div>
    </div>
  );
}

// =============================================================================================
// Equipes
// =============================================================================================

const FILTROS_EQUIPE: Filtro<Equipe>[] = [
  { id: "ativas", rotulo: "Ativas", aceita: (e) => e.ativa },
  { id: "desativadas", rotulo: "Desativadas", aceita: (e) => !e.ativa },
];

const HORAS_PADRAO: Record<Turno, [string, string]> = { D: ["07:00", "19:00"], N: ["19:00", "07:00"] };

/** Configurações › Equipes: as equipes do plantão 12x36, com o horário e a âncora da alternância por vigência. */
export function TelaEquipes() {
  const equipes = useQuery(consultaEquipes);
  const [nova, setNova] = useState(false);
  const [aberta, setAberta] = useState<string | null>(null);
  const equipe = equipes.data?.find((e) => e.id === aberta) ?? null;

  return (
    <div className="flex flex-col gap-6">
      <Cabecalho titulo="Equipes">
        <Botao tamanho="pequeno" onClick={() => setNova(true)}>
          <Plus aria-hidden className="size-3.5" />
          Nova equipe
        </Botao>
      </Cabecalho>
      {equipes.isError ? (
        <ErroLista erro={equipes.error} />
      ) : (
        <Grupo titulo="Equipes de plantão">
          <Lista
            rotulo="Equipes"
            itens={equipes.data}
            carregando={equipes.isPending}
            chave={(e) => e.id}
            textoBusca={(e) => `${e.codigo} ${e.nome ?? ""}`}
            filtros={FILTROS_EQUIPE}
            vazio={<p>Nenhuma equipe ainda. Comece por “Nova equipe”.</p>}
          >
            {(e) => (
              <button
                type="button"
                onClick={() => setAberta(e.id)}
                aria-label={`Editar ${e.codigo}`}
                className="w-full rounded-2xl text-left transition-transform duration-200 ease-mola active:scale-99"
              >
                <ItemLista
                  inicio={
                    <span className="grid h-10 min-w-14 place-items-center rounded-xl bg-primaria-fundo px-2 font-mono text-sm font-semibold text-primaria">
                      {e.codigo}
                    </span>
                  }
                  titulo={e.nome ?? `Plantão ${e.ciclo} ${ROTULO_TURNO[e.turno]}`}
                  detalhe={
                    <span className="tabular-nums">
                      {e.hora_inicio}–{e.hora_fim}
                      {e.ancora && ` · âncora ${formatarDataCurta(e.ancora)}`}
                      {` · ${e.lider ? `líder ${e.lider.nome}` : "sem líder"}`}
                      {" · "}
                      {e.em_uso === 1 ? "1 vínculo" : `${e.em_uso} vínculos`}
                    </span>
                  }
                  fim={
                    <>
                      <span className="max-sm:hidden">
                        <Situacao ativo={e.ativa} feminino />
                      </span>
                      <ChevronRight aria-hidden className="size-5 shrink-0 text-texto-fraco" />
                    </>
                  }
                />
              </button>
            )}
          </Lista>
        </Grupo>
      )}
      <Dialogo aberto={nova} aoFechar={() => setNova(false)} titulo="Nova equipe" className="md:w-lg">
        {nova && <FormNovaEquipe aoFechar={() => setNova(false)} />}
      </Dialogo>
      <Dialogo aberto={equipe !== null} aoFechar={() => setAberta(null)} titulo={equipe?.codigo ?? ""} descricao="Equipe de plantão" className="md:w-lg">
        {equipe && <EditarEquipe equipe={equipe} />}
      </Dialogo>
    </div>
  );
}

const DICA_ANCORA = "Um dia de trabalho desta equipe: a alternância do 12x36 conta a partir dele.";

function FormNovaEquipe({ aoFechar }: { aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [codigo, setCodigo] = useState("");
  const [nome, setNome] = useState("");
  const [turno, setTurno] = useState<Turno>("D");
  const [horas, setHoras] = useState<[string, string]>(HORAS_PADRAO.D);
  const [ancora, setAncora] = useState(hoje());
  const [erros, setErros] = useState<{ codigo?: string; inicio?: string; fim?: string; geral?: string }>({});
  const [salvando, setSalvando] = useState(false);

  async function enviar() {
    const e: typeof erros = {};
    if (!/^[A-Za-z0-9-]{1,16}$/.test(codigo.trim())) e.codigo = "Use de 1 a 16 letras, números ou hífen (ex.: PL1D).";
    if (!HORA.test(horas[0])) e.inicio = "Use HH:MM.";
    if (!HORA.test(horas[1])) e.fim = "Use HH:MM.";
    setErros(e);
    if (Object.keys(e).length) return;
    setSalvando(true);
    try {
      await criarEquipe({ codigo: codigo.trim().toUpperCase(), nome: nome.trim() || null, turno, hora_inicio: horas[0], hora_fim: horas[1], ancora });
      void qc.invalidateQueries({ queryKey: chavesPessoas.equipes });
      aoFechar();
      avisar("Equipe criada.");
    } catch (x) {
      if (eErroApi(x, 409, "equipe_existente")) setErros({ codigo: "Já existe uma equipe com este código." });
      else setErros({ geral: mensagemDeErro(x) ?? undefined });
    } finally {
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
      <div className="grid gap-4 sm:grid-cols-2">
        <Campo
          rotulo="Código"
          data-autofocus
          autoComplete="off"
          placeholder="PL1D"
          value={codigo}
          erro={erros.codigo}
          onChange={(e) => setCodigo(e.target.value.toUpperCase())}
          className="font-mono"
        />
        <Campo rotulo="Nome (opcional)" autoComplete="off" value={nome} onChange={(e) => setNome(e.target.value)} />
      </div>
      <Segmentos
        rotulo="Turno"
        opcoes={[
          { valor: "D", rotulo: "Diurno" },
          { valor: "N", rotulo: "Noturno" },
        ]}
        valor={turno}
        aoMudar={(t) => {
          setTurno(t);
          setHoras(HORAS_PADRAO[t]);
        }}
        className="w-full"
      />
      <div className="grid gap-4 sm:grid-cols-2">
        <Campo rotulo="Entrada" inputMode="numeric" placeholder="07:00" value={horas[0]} erro={erros.inicio} onChange={(e) => setHoras([e.target.value, horas[1]])} />
        <Campo
          rotulo="Saída"
          inputMode="numeric"
          placeholder="19:00"
          value={horas[1]}
          erro={erros.fim}
          dica={turno === "N" ? "No dia seguinte." : undefined}
          onChange={(e) => setHoras([horas[0], e.target.value])}
        />
      </div>
      <div className="flex flex-col gap-1.5">
        <CampoData rotulo="Âncora" valor={ancora} aoMudar={setAncora} atalhos={[{ rotulo: "Hoje", data: hoje() }]} />
        <p className="text-sm text-texto-suave">{DICA_ANCORA}</p>
      </div>
      {erros.geral && <Aviso tom="perigo">{erros.geral}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao type="submit" carregando={salvando}>
          Criar equipe
        </Botao>
      </div>
    </form>
  );
}

function EditarEquipe({ equipe }: { equipe: Equipe }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [codigo, setCodigo] = useState(equipe.codigo);
  const [nome, setNome] = useState(equipe.nome ?? "");
  const [horas, setHoras] = useState<[string, string]>([equipe.hora_inicio, equipe.hora_fim]);
  const [erro, setErro] = useState<string | null>(null);
  const [mudandoAncora, setMudandoAncora] = useState(false);
  const mudou =
    codigo.trim().toUpperCase() !== equipe.codigo || (nome.trim() || null) !== (equipe.nome ?? null) || horas[0] !== equipe.hora_inicio || horas[1] !== equipe.hora_fim;

  const atualizar = (e: Equipe) => {
    qc.setQueryData<Equipe[]>(chavesPessoas.equipes, (l) => l?.map((x) => (x.id === e.id ? e : x)));
    void qc.invalidateQueries({ queryKey: chavesPessoas.todas });
  };

  async function gravar(a: Parameters<typeof alterarEquipe>[1], aviso: string) {
    setErro(null);
    try {
      atualizar(await alterarEquipe(equipe.id, a));
      avisar(aviso);
    } catch (x) {
      setErro(eErroApi(x, 409, "equipe_existente") ? "Já existe uma equipe com este código." : mensagemDeErro(x));
    }
  }

  return (
    <div className="flex flex-col gap-5">
      <form
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          if (!HORA.test(horas[0]) || !HORA.test(horas[1])) return setErro("Horário inválido. Use HH:MM.");
          void gravar({ codigo: codigo.trim().toUpperCase(), nome: nome.trim() || null, hora_inicio: horas[0], hora_fim: horas[1] }, "Equipe salva.");
        }}
        className="flex flex-col gap-4"
      >
        <div className="grid gap-4 sm:grid-cols-2">
          <Campo rotulo="Código" autoComplete="off" value={codigo} onChange={(e) => setCodigo(e.target.value.toUpperCase())} className="font-mono" />
          <Campo rotulo="Nome (opcional)" autoComplete="off" value={nome} onChange={(e) => setNome(e.target.value)} />
          <Campo rotulo="Entrada" inputMode="numeric" value={horas[0]} onChange={(e) => setHoras([e.target.value, horas[1]])} />
          <Campo
            rotulo="Saída"
            inputMode="numeric"
            value={horas[1]}
            dica={equipe.turno === "N" ? "No dia seguinte." : undefined}
            onChange={(e) => setHoras([horas[0], e.target.value])}
          />
        </div>
        <p className="text-sm text-texto-suave">
          Plantão {equipe.ciclo} · turno {ROTULO_TURNO[equipe.turno]}
        </p>
        <div className="flex justify-end">
          <Botao type="submit" variante="secundaria" disabled={!mudou}>
            Salvar
          </Botao>
        </div>
      </form>
      <label className="flex items-center justify-between gap-3">
        <span className="flex flex-col">
          <span className="font-medium">Ativa</span>
          <span className="text-sm text-texto-suave">Desativada, some das escolhas novas; quem já está nela continua.</span>
        </span>
        <Interruptor
          rotulo="Ativa"
          ligado={equipe.ativa}
          aoMudar={(ativa) => void gravar({ ativa }, ativa ? "Equipe reativada." : "Equipe desativada.")}
        />
      </label>
      {erro && <Aviso tom="perigo">{erro}</Aviso>}
      <div className="flex flex-col gap-3">
        <div className="flex items-center justify-between gap-2">
          <h3 className="text-xs font-semibold tracking-wide text-texto-fraco uppercase">Âncora por vigência</h3>
          {!mudandoAncora && (
            <Botao variante="secundaria" tamanho="pequeno" onClick={() => setMudandoAncora(true)}>
              Mudar âncora
            </Botao>
          )}
        </div>
        <p className="text-sm text-texto-suave">{DICA_ANCORA}</p>
        <Trilha itens={equipe.ancoras.map((l) => ({ ...l, texto: formatarData(l.data_ancora) }))} />
        {mudandoAncora && (
          <AlterarPorData<string>
            rotuloNovo="Nova âncora"
            rotuloSalvar="Salvar âncora"
            tipoValor="data"
            versao={equipe.versao_ancoras}
            ler={(t) => (/^\d{4}-\d{2}-\d{2}$/.test(t) ? t : null)}
            motivoNaCorrecao={false}
            salvar={(c) => mudarAncora(equipe.id, c).then(atualizar)}
            aoConcluir={(c) => {
              setMudandoAncora(false);
              avisar(c.tipo === "correcao" ? "Âncora corrigida." : `Âncora alterada a partir de ${formatarData(c.a_partir_de)}.`);
            }}
          />
        )}
      </div>
      <LiderPorVigencia equipe={equipe} atualizar={atualizar} />
    </div>
  );
}

const SEM_LIDER = "-";

/**
 * Líder ou supervisora da equipe, com histórico (F1, fatia 2): aparece no topo do "Agora". Mudança fecha a linha
 * vigente na data; correção troca no lugar, com motivo (fica na auditoria). "Sem líder" deixa um buraco desde a data.
 */
function LiderPorVigencia({ equipe, atualizar }: { equipe: Equipe; atualizar: (e: Equipe) => void }) {
  const avisar = useAvisar();
  const [mudando, setMudando] = useState(false);
  const pessoas = useQuery({ ...consultaPessoas({ visao: "equipe_atual" }), enabled: mudando });
  const opcoes: OpcaoSeletor<string>[] = [
    { valor: SEM_LIDER, rotulo: "Sem líder", descricao: "A equipe fica sem líder a partir da data" },
    ...(pessoas.data ?? []).map((p) => ({
      valor: p.id,
      rotulo: p.nome,
      descricao: [p.matricula != null ? `#${p.matricula}` : null, p.equipe?.codigo === equipe.codigo ? `equipe ${equipe.codigo}` : null]
        .filter(Boolean)
        .join(" · "),
    })),
  ];
  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-center justify-between gap-2">
        <h3 className="text-xs font-semibold tracking-wide text-texto-fraco uppercase">Líder por vigência</h3>
        {!mudando && (
          <Botao variante="secundaria" tamanho="pequeno" onClick={() => setMudando(true)}>
            Trocar líder
          </Botao>
        )}
      </div>
      <p className="text-sm text-texto-suave">Quem a Direção procura primeiro no plantão. Aparece no topo do “Agora”.</p>
      {equipe.lideres.length === 0 ? (
        <p className="flex items-center gap-2 text-sm text-texto-fraco">
          <UserRoundX aria-hidden className="size-4" />
          Nenhuma líder registrada.
        </p>
      ) : (
        <Trilha itens={[...equipe.lideres].sort((a, b) => a.inicio.localeCompare(b.inicio)).map((l) => ({ ...l, texto: l.nome }))} />
      )}
      {mudando && (
        <AlterarPorData<{ pessoa_id: string | null }>
          rotuloNovo="Nova líder"
          rotuloSalvar="Salvar líder"
          tipoValor="pessoa"
          opcoes={opcoes}
          versao={equipe.versao_lideres}
          ler={(t) => (t ? { pessoa_id: t === SEM_LIDER ? null : t } : null)}
          motivoNaCorrecao
          salvar={(c) =>
            definirLider(equipe.id, { pessoa_id: c.valor.pessoa_id, a_partir_de: c.a_partir_de, tipo: c.tipo, motivo: c.motivo, versao: c.versao }).then(atualizar)
          }
          aoConcluir={(c) => {
            setMudando(false);
            avisar(c.tipo === "correcao" ? "Líder corrigida." : `Líder alterada a partir de ${formatarData(c.a_partir_de)}.`);
          }}
        />
      )}
    </div>
  );
}
