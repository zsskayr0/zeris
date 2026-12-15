import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useParams, useSearch } from "@tanstack/react-router";
import { ArrowLeft, ChevronDown, Copy, Ellipsis, GitMerge, TriangleAlert, UserRoundMinus } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useContext, useEffect, useId, useRef, useState } from "react";
import { eErroApi } from "@/api/cliente";
import { consultaEu } from "@/api/consultas";
import { permissoesPagamento } from "@/api/pagamentos";
import {
  type Cargo,
  chavesPessoas,
  consultaCargos,
  consultaEquipes,
  consultaPessoa,
  corrigirAdmissao,
  corrigirMatricula,
  desligar,
  type Equipe,
  type Escala,
  type EventoHistorico,
  type PessoaPerfil,
  ROTULO_ESCALA,
  ROTULO_TURNO,
  ROTULO_VINCULO,
  type Vinculo,
} from "@/api/pessoas";
import { Avatar } from "@/componentes/Avatar";
import {
  type Agendamento,
  Calculado,
  CampoSimples,
  CampoVigencia,
  CorrecaoDeAdmissao,
  formatarReais,
  Linha,
  opcaoDeEscala,
} from "@/componentes/pessoas/edicao";
import { EtiquetaVinculo, Matricula, SeloSituacao } from "@/componentes/pessoas/etiquetas";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Segmentos } from "@/componentes/ui/segmentos";
import { TrajetoriaDaPessoa } from "@/componentes/pessoas/LinhaDoTempo";
import { rotuloDoCampo } from "@/lib/campos";
import { AdicionarPeriodo } from "@/telas/perfil/Periodo";
import { Interruptor } from "@/componentes/ui/interruptor";
import { ItemMenu, Menu } from "@/componentes/ui/menu";
import { formatarData, formatarDataCurta, hoje, tempoEntre } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { urlFoto } from "@/lib/foto";
import { formatarDataHora } from "@/lib/formato";
import { cn } from "@/lib/utils";
import { consultaDepartamentos, type PerfilCompleto, ROTULO_ADICIONAL } from "@/api/ficha";
import { Bloco } from "./perfil/comum";
import { AdicionaisDoVinculo, textoAdicional } from "./perfil/Adicionais";
import { CamposContrato, ExperienciaDoVinculo } from "./perfil/Contrato";
import { Documentos } from "./perfil/Documentos";
import { Beneficios, Dependentes, FeriasAfastamentos } from "./perfil/Listas";
import { PagamentosDaPessoa } from "./perfil/Pagamentos";
import { Pessoais } from "./perfil/Pessoais";
import { EscalaDaPessoa } from "./perfil/Escala";
import { OcorrenciasDaPessoa } from "./perfil/Ocorrencias";
import { Trabalho } from "./perfil/Trabalho";

type Aba = "geral" | "pessoais" | "trabalho" | "vinculo" | "dependentes" | "beneficios" | "pagamentos" | "ferias" | "escala" | "ocorrencias" | "documentos" | "historico";
const ABAS_TODAS: Array<{ id: Aba; rotulo: string }> = [
  { id: "geral", rotulo: "Visão geral" },
  { id: "pessoais", rotulo: "Dados pessoais" },
  { id: "trabalho", rotulo: "Documentos de trabalho e bancário" },
  { id: "vinculo", rotulo: "Vínculo e contrato" },
  { id: "dependentes", rotulo: "Dependentes" },
  { id: "beneficios", rotulo: "Benefícios" },
  { id: "pagamentos", rotulo: "Pagamentos" },
  { id: "ferias", rotulo: "Férias e afastamentos" },
  { id: "escala", rotulo: "Escala" },
  { id: "ocorrencias", rotulo: "Ocorrências" },
  { id: "documentos", rotulo: "Documentos" },
  { id: "historico", rotulo: "Histórico" },
];

/** `inicio` nulo: desde a admissão, ainda não informada (D47). */
type LinhaVigencia = { inicio?: string | null; fim?: string | null };
const vigenteEm = <L extends LinhaVigencia>(lista: L[], d: string) => lista.find((x) => (x.inicio == null || x.inicio <= d) && (x.fim == null || d < x.fim));
const futuras = <L extends LinhaVigencia>(lista: L[], d: string) => lista.filter((x): x is L & { inicio: string } => x.inicio != null && x.inicio > d);

/** Sem data de encerramento e sem "encerramento desconhecido". */
const emAberto = (v: Vinculo) => v.encerramento == null && !v.encerramento_desconhecido;

/** O vínculo que importa hoje: o aberto; senão, o mais recente (o servidor manda do mais recente ao mais antigo). */
function vinculoAtual(p: PessoaPerfil): Vinculo | undefined {
  return p.vinculos.find(emAberto) ?? p.vinculos[0];
}

/** "PL2D · Plantão 12x36", "Expediente 5x2 · diurno" (trilhas e agendamentos). */
export function textoEscala(e: Escala): string {
  if (e.equipe) return `${e.equipe.codigo} · ${ROTULO_ESCALA[e.tipo]}`;
  return e.turno ? `${ROTULO_ESCALA[e.tipo]} · ${ROTULO_TURNO[e.turno]}` : ROTULO_ESCALA[e.tipo];
}

/** "07:00" → "07"; "07:30" fica. */
const horaCurta = (h: string) => (h.endsWith(":00") ? h.slice(0, 2) : h);

/** Linha "Escala" da ficha: "Plantão PLD1 · 07–19" ou "Expediente · Segunda a Sexta 08–17" (dias e horário do cargo). */
export function linhaEscala(e: Escala, equipes: Equipe[] | undefined, cargo: Cargo | undefined): string {
  if (e.equipe) {
    const q = equipes?.find((x) => x.id === e.equipe!.id);
    return q ? `Plantão ${e.equipe.codigo} · ${horaCurta(q.hora_inicio)}–${horaCurta(q.hora_fim)}` : `Plantão ${e.equipe.codigo}`;
  }
  if (e.tipo === "expediente_5x2") {
    const pc = cargo?.padroes;
    const horas = pc?.hora_inicio && pc.hora_fim ? `${horaCurta(pc.hora_inicio)}–${horaCurta(pc.hora_fim)}` : null;
    const partes = [pc?.dias_trabalho, horas].filter(Boolean).join(" ");
    return partes ? `Expediente · ${partes}` : "Expediente";
  }
  return textoEscala(e);
}

const ordinal = (n: number) => `${n}º`;

/** Perfil da pessoa (ZERIS-FRONTEND §3.3): cabeçalho, ações e as abas da F1. */
export function TelaPessoa() {
  const { id } = useParams({ strict: false }) as { id: string };
  const busca = useSearch({ strict: false }) as { aba?: Aba; em?: string; mesclada?: boolean };
  const navigate = useNavigate();
  const pessoa = useQuery(consultaPessoa(id));
  const { data: eu } = useQuery(consultaEu);
  const podeEditar = eu?.capacidades.editar_dados === true;
  const podeMesclar = eu?.capacidades.administrar_plataforma === true;
  // Cadastro mesclado: o servidor redireciona (308) para a sobrevivente e o fetch segue sozinho; o id do perfil difere
  // do pedido. Troca o endereço para o da sobrevivente, com um aviso discreto.
  const sobrevivente = pessoa.data && pessoa.data.id !== id ? pessoa.data.id : null;
  useEffect(() => {
    if (sobrevivente) void navigate({ to: "/pessoas/$id", params: { id: sobrevivente }, search: { mesclada: true }, replace: true } as never);
  }, [sobrevivente, navigate]);
  const aba = busca.aba ?? "geral";

  const voltar = (
    <Link
      to="/pessoas"
      search={busca.em ? { em: busca.em } : {}}
      className="-ml-2 flex w-fit items-center gap-1.5 rounded-lg px-2 py-1 text-sm font-medium text-texto-suave transition-colors hover:bg-texto/6 hover:text-texto"
    >
      <ArrowLeft aria-hidden className="size-4" />
      Pessoas
    </Link>
  );

  if (pessoa.isError) {
    return (
      <div className="flex flex-col gap-4">
        {voltar}
        <Aviso tom="perigo">{mensagemDeErro(pessoa.error)}</Aviso>
      </div>
    );
  }
  if (!pessoa.data) {
    return (
      <div className="flex flex-col gap-4" aria-busy>
        {voltar}
        <div className="flex items-center gap-4">
          <span className="esqueleto size-16 rounded-full" />
          <span className="flex flex-col gap-2">
            <span className="esqueleto h-7 w-56 rounded-lg" />
            <span className="esqueleto h-4 w-40 rounded-lg" />
          </span>
        </div>
      </div>
    );
  }

  const p = pessoa.data;
  return (
    <div className="flex flex-col gap-6">
      {voltar}
      {busca.mesclada && (
        <p role="status" className="-mb-3 flex items-center gap-2 text-sm text-texto-suave">
          <GitMerge aria-hidden className="size-4" />
          O cadastro que você abriu foi mesclado a este.
        </p>
      )}
      <Cabecalho p={p} podeEditar={podeEditar} podeMesclar={podeMesclar} />
      <ComCorrecaoDeAdmissao p={p} podeCorrigir={podeMesclar}>
        <Abas
          abas={ABAS_TODAS.filter((a) => a.id !== "pagamentos" || permissoesPagamento(eu).ver)}
          atual={aba}
          aoMudar={(a) =>
            void navigate({
              to: "/pessoas/$id",
              params: { id },
              search: (s: object) => ({
                ...s,
                aba: a === "geral" ? undefined : a,
              }),
              replace: true,
            } as never)
          }
        >
          {aba === "geral" && <VisaoGeral p={p} podeEditar={podeEditar} />}
          {aba === "pessoais" && <Pessoais p={p} podeEditar={podeEditar} />}
          {aba === "trabalho" && <Trabalho p={p} podeEditar={podeEditar} />}
          {aba === "vinculo" && <Vinculos p={p} podeEditar={podeEditar} podeCorrigirMatricula={eu?.capacidades.administrar_plataforma === true} />}
          {aba === "dependentes" && <Dependentes p={p} podeEditar={podeEditar} />}
          {aba === "beneficios" && <Beneficios p={p} podeEditar={podeEditar} />}
          {aba === "pagamentos" && <PagamentosDaPessoa p={p} />}
          {aba === "ferias" && <FeriasAfastamentos p={p} podeEditar={podeEditar} />}
          {aba === "escala" && <EscalaDaPessoa p={p} />}
          {aba === "ocorrencias" && <OcorrenciasDaPessoa p={p} podeEditar={podeEditar} />}
          {aba === "documentos" && <Documentos p={p} podeEditar={podeEditar} />}
          {aba === "historico" && <Historico p={p} />}
        </Abas>
      </ComCorrecaoDeAdmissao>
    </div>
  );
}

function Cabecalho({ p, podeEditar, podeMesclar }: { p: PerfilCompleto; podeEditar: boolean; podeMesclar: boolean }) {
  const avisar = useAvisar();
  const navigate = useNavigate();
  const [desligando, setDesligando] = useState(false);
  const hj = hoje();
  const v = vinculoAtual(p);
  const cargo = v && (vigenteEm(v.cargo, v.encerramento ?? hj) ?? v.cargo.at(-1));
  const escala = v && (vigenteEm(v.escala, v.encerramento ?? hj) ?? v.escala.at(-1));
  const aberto = v && emAberto(v);
  const inicio = v?.inicio;
  return (
    <header className="flex flex-wrap items-start gap-x-4 gap-y-3">
      {/* A pessoa ainda não tem foto própria: com usuário ligado, vale a foto dele. */}
      <Avatar
        nome={p.nome}
        login={p.id}
        matiz={null}
        simbolo={null}
        foto={p.usuario ? urlFoto(p.usuario.id, p.usuario.foto) : null}
        className="size-12 shrink-0 text-base sm:size-16 sm:text-xl"
      />
      <div className="flex min-w-0 flex-1 flex-col gap-1.5">
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
          {p.matricula != null && (
            <Matricula n={p.matricula} className="rounded-lg bg-texto/6 px-2 py-0.5 text-lg font-semibold text-texto-suave" />
          )}
          <h1 className="text-2xl font-bold tracking-tight sm:text-3xl">
            {p.nome}
            {p.apelido && <span className="ml-2 text-xl font-medium text-texto-suave">({p.apelido})</span>}
          </h1>
          <SeloSituacao situacao={p.situacao} />
          {v && <EtiquetaVinculo tipo={v.tipo} />}
        </div>
        <p className="text-texto-suave">
          {cargo?.valor.nome ?? "Sem cargo"}
          {escala?.valor.equipe && (
            <>
              {" · "}
              <span className="font-mono text-texto">{escala.valor.equipe.codigo}</span>
              {escala.valor.equipe.turno === "N" ? " (noturno)" : " (diurno)"}
            </>
          )}
          {escala && !escala.valor.equipe && ` · ${textoEscala(escala.valor)}`}
        </p>
        <p className="text-sm text-texto-fraco">
          {inicio && aberto && <>Na casa há {tempoEntre(inicio, hj)}</>}
          {v && !aberto && v.encerramento && <>Desligamento em {formatarData(v.encerramento)}</>}
          {v && !aberto && v.encerramento_desconhecido && <>Encerramento em data desconhecida</>}
          {v && v.numero > 1 && (
            <>
              {" · "}
              {ordinal(v.numero)} vínculo
              {v.inicio && ` (readmissão em ${v.inicio.slice(5, 7)}/${v.inicio.slice(0, 4)})`}
            </>
          )}
          {p.usuario && (
            <>
              {" · "}
              Usuário: <span className="font-mono">{p.usuario.login}</span>
              {!p.usuario.ativo && " (desativado)"}
            </>
          )}
        </p>
        <OutrasMatriculas p={p} />
      </div>
      <div className="flex shrink-0 items-center gap-2 max-sm:w-full">
        {p.telefone && (
          <Botao
            variante="secundaria"
            onClick={() => {
              const t = p.telefone!;
              navigator.clipboard
                ?.writeText(t)
                .then(() => avisar("Telefone copiado."))
                .catch(() => avisar("Não foi possível copiar o telefone.", "perigo"));
            }}
          >
            <Copy aria-hidden className="size-4" />
            Copiar telefone
          </Botao>
        )}
        {((podeEditar && aberto && v) || podeMesclar) && (
          <Menu
            rotulo="Mais ações"
            botao={
              <button
                type="button"
                aria-label="Mais ações"
                className="grid size-10 place-items-center rounded-xl bg-texto/8 text-texto-suave transition-colors hover:bg-texto/12 hover:text-texto"
              >
                <Ellipsis aria-hidden className="size-5" />
              </button>
            }
          >
            {podeMesclar && (
              <ItemMenu
                icone={<GitMerge className="size-4" />}
                aoEscolher={() => void navigate({ to: "/pessoas/mesclar", search: { a: p.id } } as never)}
              >
                Esta pessoa está duplicada…
              </ItemMenu>
            )}
            {podeEditar && aberto && v && (
              <ItemMenu perigo icone={<UserRoundMinus className="size-4" />} aoEscolher={() => setDesligando(true)}>
                Desligar
              </ItemMenu>
            )}
          </Menu>
        )}
      </div>
      {v && <Desligar aberto={desligando} aoFechar={() => setDesligando(false)} pessoa={p} vinculo={v} />}
    </header>
  );
}

function Desligar({ aberto, aoFechar, pessoa, vinculo }: { aberto: boolean; aoFechar: () => void; pessoa: PessoaPerfil; vinculo: Vinculo }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [data, setData] = useState(hoje());
  const [desconhecida, setDesconhecida] = useState(false);
  const [motivo, setMotivo] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);

  async function confirmar() {
    if (!desconhecida && !motivo.trim()) return setErro("Informe o motivo do desligamento.");
    setSalvando(true);
    setErro(null);
    try {
      const perfil = await desligar(vinculo.id, desconhecida ? { desconhecida, motivo: motivo.trim() || null } : { data, motivo: motivo.trim() });
      qc.setQueryData(chavesPessoas.perfil(pessoa.id), perfil);
      void qc.invalidateQueries({ queryKey: ["pessoas", "lista"] });
      aoFechar();
      avisar("Desligamento registrado.");
    } catch (e) {
      setErro(mensagemDeErro(e));
    } finally {
      setSalvando(false);
    }
  }

  return (
    <Dialogo
      aberto={aberto}
      aoFechar={aoFechar}
      titulo={`Desligar ${pessoa.nome}`}
      descricao="O vínculo fica encerrado no último dia informado. O cadastro e o histórico continuam."
    >
      <form
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          void confirmar();
        }}
        className="flex flex-col gap-4"
      >
        {!desconhecida && <CampoData rotulo="Último dia" valor={data} aoMudar={setData} atalhos={[{ rotulo: "Hoje", data: hoje() }]} />}
        <label className="flex items-center justify-between gap-3 text-sm text-texto-suave">
          Não se sabe a data (cadastro antigo)
          <Interruptor rotulo="Não se sabe a data" ligado={desconhecida} aoMudar={setDesconhecida} />
        </label>
        <Campo
          rotulo={desconhecida ? "Motivo (opcional)" : "Motivo"}
          value={motivo}
          autoComplete="off"
          onChange={(e) => setMotivo(e.target.value)}
          erro={erro ?? undefined}
        />
        <div className="flex justify-end gap-2">
          <Botao variante="fantasma" onClick={aoFechar}>
            Cancelar
          </Botao>
          <Botao type="submit" variante="perigo" carregando={salvando}>
            Desligar
          </Botao>
        </div>
      </form>
    </Dialogo>
  );
}

/**
 * Correção da matrícula (só Direção): quem cadastra escolhe o número só no cadastro; depois, só a Direção corrige, com
 * motivo, e a correção fica no histórico. O número anterior fica livre (12106b8); o 0 vale (4011b48).
 */
function CorrigirMatricula({ p, v }: { p: PessoaPerfil; v: PerfilCompleto["vinculos"][number] }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [aberto, setAberto] = useState(false);
  const [numero, setNumero] = useState("");
  const [motivo, setMotivo] = useState("");
  const [erros, setErros] = useState<{ numero?: string; motivo?: string; geral?: string }>({});
  const [salvando, setSalvando] = useState(false);

  function abrir() {
    setNumero(v.matricula == null ? "" : String(v.matricula));
    setMotivo("");
    setErros({});
    setAberto(true);
  }

  async function confirmar() {
    const e: typeof erros = {};
    if (!/^(0|[1-9]\d{0,6})$/.test(numero)) e.numero = "Use um número de 0 a 9999999.";
    else if (Number(numero) === v.matricula) e.numero = "É a matrícula atual. Informe o número certo.";
    if (!motivo.trim()) e.motivo = "Informe o motivo da correção.";
    setErros(e);
    if (Object.keys(e).length) return;
    setSalvando(true);
    try {
      const perfil = await corrigirMatricula(v.id, { matricula: Number(numero), motivo: motivo.trim(), versao: v.versao });
      qc.setQueryData(chavesPessoas.perfil(p.id), perfil);
      void qc.invalidateQueries({ queryKey: ["pessoas", "lista"] });
      setAberto(false);
      avisar(`Matrícula corrigida para #${numero}.`);
    } catch (x) {
      if (eErroApi(x, 409, "matricula_em_uso")) setErros({ numero: `A matrícula #${numero} já é de outro vínculo.` });
      else if (eErroApi(x, 409, "conflito_campo")) {
        setErros({ geral: "Outra pessoa alterou este vínculo enquanto você corrigia. Os dados foram relidos; confira e tente de novo." });
        void qc.invalidateQueries({ queryKey: chavesPessoas.perfil(p.id) });
      } else setErros({ geral: mensagemDeErro(x) ?? undefined });
    } finally {
      setSalvando(false);
    }
  }

  return (
    <>
      <Botao variante="fantasma" tamanho="pequeno" onClick={abrir} aria-label={`Corrigir a matrícula do ${ordinal(v.numero)} vínculo`}>
        Corrigir
      </Botao>
      <Dialogo
        aberto={aberto}
        aoFechar={() => setAberto(false)}
        titulo="Corrigir matrícula"
        descricao={`${ordinal(v.numero)} vínculo de ${p.nome}. O número atual fica livre para outra pessoa.`}
        className="md:w-md"
      >
        <form
          noValidate
          onSubmit={(e) => {
            e.preventDefault();
            void confirmar();
          }}
          className="flex flex-col gap-4"
        >
          <Campo
            rotulo="Matrícula certa"
            inputMode="numeric"
            autoComplete="off"
            data-autofocus
            value={numero}
            erro={erros.numero}
            onChange={(e) => setNumero(e.target.value.replace(/\D/g, ""))}
          />
          <Campo rotulo="Motivo" autoComplete="off" value={motivo} erro={erros.motivo} onChange={(e) => setMotivo(e.target.value)} />
          {erros.geral && <Aviso tom="perigo">{erros.geral}</Aviso>}
          <div className="flex justify-end gap-2">
            <Botao variante="fantasma" onClick={() => setAberto(false)}>
              Cancelar
            </Botao>
            <Botao type="submit" carregando={salvando}>
              Corrigir
            </Botao>
          </div>
        </form>
      </Dialogo>
    </>
  );
}

type VinculoDoPerfil = PerfilCompleto["vinculos"][number];

/** O que anda junto com a admissão: as séries cuja primeira linha começa nela, e a experiência. */
export function previaAdmissao(v: VinculoDoPerfil, nova: string): string | null {
  if (!v.inicio || nova === v.inicio) return null;
  const series: Array<[string, Array<{ inicio?: string | null }>]> = [
    ["Cargo", v.cargo],
    ["escala", v.escala],
    ["salário", v.salario_excecao],
    ["departamento", v.departamento],
  ];
  const nomes = series.filter(([, s]) => s.some((l) => l.inicio === v.inicio)).map(([n]) => n.toLocaleLowerCase("pt-BR"));
  if (v.experiencia?.inicio === v.inicio) nomes.push("experiência");
  if (!nomes.length) return null;
  const lista = nomes.length === 1 ? nomes[0]! : `${nomes.slice(0, -1).join(", ")} e ${nomes.at(-1)}`;
  const texto = `${lista[0]!.toLocaleUpperCase("pt-BR")}${lista.slice(1)}`;
  return `${texto} ${nomes.length === 1 ? "passa" : "passam"} a valer desde ${formatarData(nova)}.`;
}

/** Correção da data de admissão (Direção): uma data, motivo opcional e a prévia do que anda junto. */
function CorrigirAdmissao({ p, v, inicial, aoFechar }: { p: PessoaPerfil; v: VinculoDoPerfil; inicial: string; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [data, setData] = useState<string | null>(inicial);
  const [motivo, setMotivo] = useState("");
  const [erro, setErro] = useState<{ data?: string; geral?: string }>({});
  const [salvando, setSalvando] = useState(false);
  const previa = data ? previaAdmissao(v, data) : null;

  async function confirmar() {
    if (!data) return setErro({ data: "Informe a data." });
    if (data === v.inicio) return setErro({ data: "É a admissão atual." });
    setSalvando(true);
    try {
      const perfil = await corrigirAdmissao(v.id, { inicio: data, motivo: motivo.trim() || null, versao: v.versao });
      qc.setQueryData(chavesPessoas.perfil(p.id), perfil);
      void qc.invalidateQueries({ queryKey: ["pessoas", "lista"] });
      aoFechar();
      avisar(`Admissão corrigida para ${formatarData(data)}.`);
    } catch (x) {
      if (eErroApi(x, 409, "conflito_campo")) {
        setErro({ geral: "O vínculo mudou enquanto você corrigia. Confira e tente de novo." });
        void qc.invalidateQueries({ queryKey: chavesPessoas.perfil(p.id) });
      } else setErro({ geral: mensagemDeErro(x) ?? undefined });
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
      <CampoData
        rotulo="Admissão"
        valor={data}
        aoMudar={(d) => {
          setData(d);
          setErro({});
        }}
        erro={erro.data ?? null}
      />
      {previa && <p className="text-sm text-texto-suave">{previa}</p>}
      <Campo rotulo="Motivo (opcional)" autoComplete="off" value={motivo} onChange={(e) => setMotivo(e.target.value)} />
      {erro.geral && <Aviso tom="perigo">{erro.geral}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao type="submit" carregando={salvando}>
          Corrigir
        </Botao>
      </div>
    </form>
  );
}

/**
 * Dá a qualquer aba o "Corrigir admissão" (botão do vínculo e o erro `antes_da_admissao` ao mudar cargo, equipe…).
 * Só a Direção corrige a admissão (`administrar_plataforma`), como a matrícula.
 */
function ComCorrecaoDeAdmissao({ p, podeCorrigir, children }: { p: PerfilCompleto; podeCorrigir: boolean; children: ReactNode }) {
  const [admissao, setAdmissao] = useState<{ v: VinculoDoPerfil; inicial: string } | null>(null);
  const abrir = (vinculoId: string, inicial: string) => {
    const v = p.vinculos.find((x) => x.id === vinculoId);
    if (v) setAdmissao({ v, inicial });
  };
  return (
    <CorrecaoDeAdmissao value={podeCorrigir ? abrir : null}>
      {children}
      <Dialogo aberto={!!admissao} aoFechar={() => setAdmissao(null)} titulo="Corrigir admissão" className="md:w-md">
        {admissao && (
          <CorrigirAdmissao key={`${admissao.v.id}-${admissao.inicial}`} p={p} v={admissao.v} inicial={admissao.inicial} aoFechar={() => setAdmissao(null)} />
        )}
      </Dialogo>
    </CorrecaoDeAdmissao>
  );
}

/** Abas próprias (padrão ARIA): setas, Home e End trocam; a aba fica na URL. */
function Abas({ abas: ABAS, atual, aoMudar, children }: { abas: typeof ABAS_TODAS; atual: Aba; aoMudar: (a: Aba) => void; children: ReactNode }) {
  const id = useId();
  const lista = useRef<HTMLDivElement>(null);
  function teclas(e: KeyboardEvent) {
    const i = ABAS.findIndex((a) => a.id === atual);
    const destino = {
      ArrowRight: i + 1,
      ArrowLeft: i - 1,
      Home: 0,
      End: ABAS.length - 1,
    }[e.key];
    if (destino === undefined) return;
    e.preventDefault();
    const a = ABAS[(destino + ABAS.length) % ABAS.length]!;
    aoMudar(a.id);
    requestAnimationFrame(() => lista.current?.querySelector<HTMLElement>(`[data-aba="${a.id}"]`)?.focus());
  }
  return (
    <div className="flex flex-col gap-5">
      <div ref={lista} role="tablist" aria-label="Seções do perfil" onKeyDown={teclas} className="-mx-1 flex gap-1 overflow-x-auto px-1 pb-1">
        {ABAS.map((a) => {
          const ativa = a.id === atual;
          return (
            <button
              key={a.id}
              type="button"
              role="tab"
              id={`${id}-${a.id}`}
              data-aba={a.id}
              aria-selected={ativa}
              aria-controls={`${id}-painel`}
              tabIndex={ativa ? 0 : -1}
              onClick={() => aoMudar(a.id)}
              className={cn(
                "relative h-10 shrink-0 rounded-xl px-4 font-medium whitespace-nowrap transition-colors",
                ativa ? "bg-primaria-fundo text-primaria" : "text-texto-suave hover:bg-texto/6 hover:text-texto",
              )}
            >
              {a.rotulo}
            </button>
          );
        })}
      </div>
      <div key={atual} id={`${id}-painel`} role="tabpanel" aria-labelledby={`${id}-${atual}`} className="anima-painel">
        {children}
      </div>
    </div>
  );
}

/** Cargo, departamento, escala e salário do vínculo (classe B), com as mudanças agendadas. */
function CamposDoVinculo({ p, v, podeEditar }: { p: PerfilCompleto; v: Vinculo; podeEditar: boolean }) {
  const { data: cargos } = useQuery(consultaCargos);
  const { data: equipes } = useQuery(consultaEquipes);
  const { data: departamentos } = useQuery(consultaDepartamentos);
  const hj = hoje();
  const ref = v.encerramento && v.encerramento < hj ? v.encerramento : hj;
  const editavel = podeEditar && emAberto(v);
  // O externo não tem cargo, escala nem salário.
  if (v.tipo === "externo_extra") return null;
  const cargo = vigenteEm(v.cargo, ref);
  const escala = vigenteEm(v.escala, ref);
  const salario = vigenteEm(v.salario_excecao, ref);
  const vc = p.vinculos.find((x) => x.id === v.id);
  const dep = vc && vigenteEm(vc.departamento, ref);
  const agDep: Agendamento[] = futuras(vc?.departamento ?? [], hj).map((x) => ({ rotulo: x.valor.nome, a_partir_de: x.inicio }));
  const agCargo: Agendamento[] = futuras(v.cargo, hj).map((x) => ({
    rotulo: x.valor.nome,
    a_partir_de: x.inicio,
  }));
  const agEscala: Agendamento[] = futuras(v.escala, hj).map((x) => ({
    rotulo: x.valor.equipe?.codigo ?? textoEscala(x.valor),
    a_partir_de: x.inicio,
  }));
  const agSalario: Agendamento[] = futuras(v.salario_excecao, hj).map((x) => ({
    rotulo: formatarReais(x.valor_centavos),
    a_partir_de: x.inicio,
  }));
  // Opções ativas, mais a atual (mesmo desativada, para aparecer no seletor).
  const opcoesCargo = (cargos ?? []).filter((c) => c.ativo || c.id === cargo?.valor.id).map((c) => ({ valor: c.id, rotulo: c.nome }));
  const opcoesEscala = [
    ...(equipes ?? [])
      .filter((e) => e.ativa || e.id === escala?.valor.equipe?.id)
      .map((e) => ({
        valor: `equipe:${e.id}`,
        rotulo: e.codigo,
        descricao: `Plantão 12x36 · ${ROTULO_TURNO[e.turno]}`,
      })),
    {
      valor: "expediente_5x2:",
      rotulo: "Expediente",
      descricao: "5x2",
    },
    {
      valor: "jornada_programada:",
      rotulo: ROTULO_ESCALA.jornada_programada,
      descricao: "Dias e horários combinados",
    },
  ];
  if (escala && !opcoesEscala.some((o) => o.valor === opcaoDeEscala(escala.valor))) {
    opcoesEscala.push({
      valor: opcaoDeEscala(escala.valor),
      rotulo: textoEscala(escala.valor),
      descricao: "Atual",
    });
  }
  return (
    <>
      <CampoVigencia
        rotulo="Cargo"
        campo="cargo"
        versao={v.versoes.cargo}
        vinculoId={v.id}
        pessoaId={p.id}
        podeEditar={editavel}
        atual={cargo ? { valor: cargo.valor.id, rotulo: cargo.valor.nome } : null}
        desde={cargo?.inicio ?? null}
        desdeAConfirmar={!!cargo && !cargo.inicio}
        agendadas={agCargo}
        opcoes={opcoesCargo}
      />
      {vc && (
        <CampoVigencia
          rotulo="Departamento"
          campo="departamento"
          versao={vc.versoes.departamento}
          vinculoId={v.id}
          pessoaId={p.id}
          podeEditar={editavel}
          padrao="proximo_mes"
          atual={dep ? { valor: dep.valor.id, rotulo: dep.valor.nome } : null}
          desde={dep?.inicio ?? null}
          desdeAConfirmar={!!dep && !dep.inicio}
          agendadas={agDep}
          opcoes={(departamentos ?? []).filter((d) => d.ativo || d.id === dep?.valor.id).map((d) => ({ valor: d.id, rotulo: d.nome }))}
        />
      )}
      <CampoVigencia
        rotulo="Escala"
        rotuloNovo="Nova escala"
        campo="escala"
        versao={v.versoes.escala}
        vinculoId={v.id}
        pessoaId={p.id}
        podeEditar={editavel}
        padrao="proximo_mes"
        atual={
          escala
            ? {
                valor: opcaoDeEscala(escala.valor),
                texto: linhaEscala(escala.valor, equipes, cargos?.find((c) => c.id === cargo?.valor.id)),
                rotulo: linhaEscala(escala.valor, equipes, cargos?.find((c) => c.id === cargo?.valor.id)),
              }
            : null
        }
        desde={escala?.inicio ?? null}
        desdeAConfirmar={!!escala && !escala.inicio}
        agendadas={agEscala}
        opcoes={opcoesEscala}
      />
      {p.visivel.remuneracao && (
        <CampoVigencia
          rotulo="Salário"
          campo="salario"
          versao={v.versoes.salario}
          vinculoId={v.id}
          pessoaId={p.id}
          podeEditar={editavel}
          agendadas={agSalario}
          atual={
            v.salario_efetivo
              ? {
                  // O valor comparado é o individual; vale o do cargo → "" (vazio no balão = voltar ao do cargo).
                  valor: v.salario_efetivo.origem === "individual" ? String(v.salario_efetivo.valor_centavos) : "",
                  texto: `${formatarReais(v.salario_efetivo.valor_centavos)}${v.salario_efetivo.origem === "individual" ? "" : " (do cargo)"}`,
                  rotulo: (
                    <>
                      <span className="tabular-nums">{formatarReais(v.salario_efetivo.valor_centavos)}</span>
                      <span className="font-normal text-texto-suave">
                        {" · "}
                        {v.salario_efetivo.origem === "individual" ? "individual" : "do cargo"}
                      </span>
                    </>
                  ),
                }
              : null
          }
          desde={salario?.inicio ?? null}
          desdeAConfirmar={!!salario && !salario.inicio}
          formatarValor={(c) => formatarReais(Number(c))}
        />
      )}
    </>
  );
}

function VisaoGeral({ p, podeEditar }: { p: PerfilCompleto; podeEditar: boolean }) {
  const v = vinculoAtual(p);
  const hj = hoje();
  const recentes = p.historico.filter((h) => h.acao !== "correcao" && h.data <= hj).slice(0, 4);
  return (
    <div className="grid gap-4 lg:grid-cols-5">
      {p.pendencias.length > 0 && (
        <section aria-label="Pendências" className="anima-item flex flex-col gap-2 rounded-3xl bg-aviso-fundo px-5 py-4 lg:col-span-5">
          {p.pendencias.map((x) => (
            <p key={`${x.tipo}-${x.alvo_id}`} className="flex items-center gap-2">
              <TriangleAlert aria-hidden className="size-4 shrink-0 text-aviso" />
              <span className="font-medium">{x.texto}</span>
              {/* "A confirmar" (D47) não tem data. */}
              {x.data && <span className="text-texto-suave tabular-nums">· {formatarData(x.data)}</span>}
            </p>
          ))}
        </section>
      )}
      <Bloco titulo="Situação atual" className="lg:col-span-3">
        <Calculado
          rotulo="Situação"
          valor={<SeloSituacao situacao={p.situacao} />}
          explicacao="Derivada dos vínculos: ativa enquanto houver um vínculo sem encerramento na data de hoje."
        />
        <Linha rotulo="Matrícula">
          <Matricula n={p.matricula} className="font-semibold" />
        </Linha>
        {v && <CamposDoVinculo p={p} v={v} podeEditar={podeEditar} />}
        {v?.inicio && emAberto(v) && (
          <Calculado
            rotulo="Tempo de casa"
            valor={tempoEntre(v.inicio, hj)}
            explicacao={`Do início do vínculo atual (${formatarData(v.inicio)}) até hoje.`}
          />
        )}
      </Bloco>
      <div className="flex flex-col gap-4 lg:col-span-2">
        <Bloco titulo="Contato">
          <CampoSimples pessoa={p} campo="telefone" rotulo="Telefone" tipo="telefone" podeEditar={podeEditar} />
          <CampoSimples pessoa={p} campo="email" rotulo="E-mail" tipo="email" podeEditar={podeEditar} />
        </Bloco>
        {recentes.length > 0 && (
          <Bloco titulo="Últimas alterações">
            <ol className="flex flex-col gap-3 py-2">
              {recentes.map((h) => (
                <li key={h.id} className="flex flex-col">
                  <span className="text-sm">{descrever(h)}</span>
                  <span className="text-xs text-texto-fraco tabular-nums">{formatarData(h.data)}</span>
                </li>
              ))}
            </ol>
          </Bloco>
        )}
      </div>
    </div>
  );
}

/** Período de uma matrícula em anos: "2019–2021", "2019" (mesmo ano), "2019–?" (fim desconhecido) ou "desde 2024" (em aberto). */
function periodoMatricula(m: PerfilCompleto["matriculas"][number]) {
  const ini = m.inicio?.slice(0, 4) ?? "?";
  if (m.encerramento_desconhecido) return `${ini}–?`;
  if (!m.encerramento) return `desde ${ini}`;
  const fim = m.encerramento.slice(0, 4);
  return fim === ini ? ini : `${ini}–${fim}`;
}

/** As matrículas que não são a atual, discretas, cada uma com o período do seu vínculo: "antes #12 · 2019–2021". */
function OutrasMatriculas({ p }: { p: PerfilCompleto }) {
  const outras = p.matriculas.filter((m) => !m.atual).sort((a, b) => b.numero - a.numero);
  if (outras.length === 0) return null;
  return (
    <p className="text-sm text-texto-fraco">
      {outras.map((m, i) => (
        <span key={m.vinculo_id}>
          {i > 0 && "; "}
          {!m.encerramento && !m.encerramento_desconhecido ? "também " : "antes "}
          <Matricula n={m.matricula} />
          {` · ${periodoMatricula(m)}`}
        </span>
      ))}
    </p>
  );
}

function Vinculos({ p, podeEditar, podeCorrigirMatricula }: { p: PerfilCompleto; podeEditar: boolean; podeCorrigirMatricula: boolean }) {
  const atual = vinculoAtual(p);
  const [abertos, setAbertos] = useState<string[]>(atual ? [atual.id] : []);
  const abrirAdmissao = useContext(CorrecaoDeAdmissao);
  return (
    <div className="flex flex-col gap-3">
      {p.vinculos.map((v) => {
        const aberto = abertos.includes(v.id);
        const idCorpo = `vinculo-${v.id}`;
        const editarPeriodo = podeEditar && v.tipo !== "externo_extra";
        return (
          <section key={v.id} className="anima-item overflow-hidden rounded-3xl bg-superficie shadow-suave">
            <h2>
              <button
                type="button"
                aria-expanded={aberto}
                aria-controls={idCorpo}
                onClick={() => setAbertos((l) => (aberto ? l.filter((x) => x !== v.id) : [...l, v.id]))}
                className="flex w-full flex-wrap items-center gap-x-3 gap-y-1 px-5 py-4 text-left transition-colors hover:bg-texto/4"
              >
                <span className="text-lg font-semibold">{ordinal(v.numero)} vínculo</span>
                {v.matricula != null && <Matricula n={v.matricula} className="rounded-md bg-texto/6 px-1.5 py-0.5 text-sm font-semibold text-texto-suave" />}
                <EtiquetaVinculo tipo={v.tipo} />
                <span className="text-sm text-texto-suave tabular-nums">
                  {v.inicio ? formatarData(v.inicio) : v.tipo === "externo_extra" ? "sem data de início" : "a confirmar"} –{" "}
                  {v.encerramento ? formatarData(v.encerramento) : v.encerramento_desconhecido ? "encerramento desconhecido" : "em aberto"}
                </span>
                <ChevronDown
                  aria-hidden
                  className={cn("ml-auto size-5 text-texto-fraco transition-transform duration-200", aberto && "rotate-180")}
                />
              </button>
            </h2>
            {aberto && (
              <div id={idCorpo} className="anima-painel grid gap-x-8 px-5 pb-5 lg:grid-cols-2">
                <dl className="flex flex-col">
                  <Linha rotulo="Matrícula">
                    <span className="flex flex-wrap items-center gap-2">
                      <Matricula n={v.matricula} className="font-semibold" />
                      {podeCorrigirMatricula && <CorrigirMatricula p={p} v={v} />}
                    </span>
                  </Linha>
                  <Linha rotulo="Tipo">{ROTULO_VINCULO[v.tipo]}</Linha>
                  <Linha rotulo="Admissão">
                    <span className="flex flex-wrap items-center gap-2">
                      <span className="tabular-nums">{!v.inicio && v.tipo !== "externo_extra" ? "a confirmar" : formatarData(v.inicio)}</span>
                      {abrirAdmissao && v.tipo !== "externo_extra" && (
                        <Botao
                          variante="fantasma"
                          tamanho="pequeno"
                          onClick={() => abrirAdmissao(v.id, v.inicio ?? "")}
                          aria-label={`Corrigir a admissão do ${ordinal(v.numero)} vínculo`}
                        >
                          Corrigir
                        </Botao>
                      )}
                    </span>
                  </Linha>
                  <Linha rotulo="Encerramento">
                    {v.encerramento ? (
                      <span className="tabular-nums">{formatarData(v.encerramento)}</span>
                    ) : v.encerramento_desconhecido ? (
                      <span className="text-aviso">Desconhecido</span>
                    ) : (
                      <span className="text-texto-suave">Em aberto</span>
                    )}
                  </Linha>
                  {v.motivo_encerramento && <Linha rotulo="Motivo">{v.motivo_encerramento}</Linha>}
                  {v.especialidade && <Linha rotulo="Especialidade">{v.especialidade}</Linha>}
                  <CamposDoVinculo p={p} v={v} podeEditar={podeEditar} />
                  <CamposContrato p={p} v={v} podeEditar={podeEditar} />
                  {p.visivel.remuneracao && v.tipo !== "externo_extra" && <AdicionaisDoVinculo pessoaId={p.id} v={v} podeEditar={podeEditar && emAberto(v)} />}
                </dl>
                <div className="flex flex-col gap-4 pt-2">
                  <Trilha
                    titulo="Cargos"
                    acao={editarPeriodo && <AdicionarPeriodo p={p} v={v} serie="cargo" />}
                    fimVinculo={v.encerramento}
                    itens={v.cargo.map((x) => ({
                      id: x.id,
                      inicio: x.inicio,
                      fim: x.fim,
                      texto: x.valor.nome,
                    }))}
                  />
                  <Trilha
                    titulo="Escala"
                    acao={editarPeriodo && <AdicionarPeriodo p={p} v={v} serie="escala" />}
                    fimVinculo={v.encerramento}
                    itens={v.escala.map((x) => ({
                      id: x.id,
                      inicio: x.inicio,
                      fim: x.fim,
                      texto: textoEscala(x.valor),
                    }))}
                  />
                  {(v.salario_excecao.length > 0 || (editarPeriodo && p.visivel.remuneracao && v.tipo !== "externo_extra")) && (
                    <Trilha
                      titulo="Salário individual"
                      acao={editarPeriodo && p.visivel.remuneracao && <AdicionarPeriodo p={p} v={v} serie="salario" />}
                      fimVinculo={v.encerramento}
                      itens={v.salario_excecao.map((x) => ({
                        id: x.id,
                        inicio: x.inicio,
                        fim: x.fim,
                        texto: formatarReais(x.valor_centavos),
                      }))}
                    />
                  )}
                  {(v.departamento.length > 1 || (editarPeriodo && v.departamento.length > 0)) && (
                    <Trilha
                      titulo="Departamento"
                      acao={editarPeriodo && <AdicionarPeriodo p={p} v={v} serie="departamento" />}
                      fimVinculo={v.encerramento}
                      itens={v.departamento.map((x) => ({ id: x.id, inicio: x.inicio, fim: x.fim, texto: x.valor.nome }))}
                    />
                  )}
                  {v.adicionais.length > 0 && (
                    <Trilha
                      titulo="Adicionais"
                      fimVinculo={v.encerramento}
                      itens={v.adicionais.map((x) => ({ id: x.id, inicio: x.inicio, fim: x.fim, texto: `${ROTULO_ADICIONAL[x.tipo]}: ${textoAdicional(x)}` }))}
                    />
                  )}
                  <ExperienciaDoVinculo p={p} v={v} podeEditar={podeEditar} />
                </div>
              </div>
            )}
          </section>
        );
      })}
    </div>
  );
}

/** As vigências de um campo, da mais nova à mais antiga; `fim` é o 1º dia fora, então mostra a véspera. */
function Trilha({
  titulo,
  itens,
  fimVinculo,
  acao,
}: {
  titulo: string;
  /** "Adicionar período", ao lado do título. */
  acao?: ReactNode;
  itens: Array<{
    id: string;
    inicio?: string | null | undefined;
    fim?: string | null | undefined;
    texto: string;
  }>;
  /** Último dia do vínculo (inclusive), se encerrado: a vigência aberta termina nele. */
  fimVinculo?: string | null | undefined;
}) {
  const hj = hoje();
  return (
    <div>
      <div className="mb-2 flex items-center justify-between gap-2">
        <h3 className="text-xs font-semibold tracking-wide text-texto-fraco uppercase">{titulo}</h3>
        {acao}
      </div>
      {itens.length === 0 && <p className="text-sm text-texto-fraco">—</p>}
      <ol className="flex flex-col gap-1.5 border-l-2 border-texto/10 pl-4">
        {[...itens].reverse().map((x) => {
          const vigente = (x.inicio == null || x.inicio <= hj) && (x.fim == null || hj < x.fim) && (fimVinculo == null || hj <= fimVinculo);
          const agendada = x.inicio != null && x.inicio > hj;
          return (
            <li key={x.id} className="relative flex flex-wrap items-baseline gap-x-2">
              <span
                aria-hidden
                className={cn("absolute top-2 -left-5.25 size-2 rounded-full", vigente ? "bg-primaria" : agendada ? "bg-info" : "bg-texto/25")}
              />
              <span className={vigente ? "font-medium" : "text-texto-suave"}>{x.texto}</span>
              <span className="text-xs text-texto-fraco tabular-nums">
                {x.inicio ? formatarDataCurta(x.inicio) : "a confirmar"} – {x.fim ? formatarDataCurta(diaAnterior(x.fim)) : fimVinculo ? formatarDataCurta(fimVinculo) : "hoje"}
                {agendada && " · agendada"}
              </span>
            </li>
          );
        })}
      </ol>
    </div>
  );
}

function diaAnterior(d: string): string {
  const t = new Date(`${d}T12:00:00Z`);
  t.setUTCDate(t.getUTCDate() - 1);
  return t.toISOString().slice(0, 10);
}

/** O servidor já manda `antes`/`depois` prontos para ler (nomes, datas e valores formatados, mascarados). */
function descrever(h: EventoHistorico): string {
  const troca = `${rotuloDoCampo(h.campo)}: ${h.antes ?? "vazio"} → ${h.depois ?? "vazio"}`;
  switch (h.acao) {
    case "criacao":
      return h.campo === "cadastro" ? `Cadastro · ${h.depois ?? ""}` : `Admissão · ${h.depois ?? ""}`;
    case "readmissao":
      return `Readmissão · ${h.depois ?? ""}`;
    case "desligamento":
      return h.depois ?? "Desligamento";
    case "agendada":
      return `Agendada · ${troca}`;
    case "correcao":
      return `Correção · ${troca}`;
    default:
      return troca;
  }
}

/** Linha do tempo derivada: a data do fato manda; o registro aparece em cinza; correções ocultas por padrão. */
function Historico({ p }: { p: PessoaPerfil }) {
  const [visao, setVisao] = useState<"registro" | "linha">("registro");
  return (
    <div className="flex flex-col gap-4">
      <Segmentos
        rotulo="Visão do histórico"
        opcoes={[
          { valor: "registro", rotulo: "Registro" },
          { valor: "linha", rotulo: "Linha do tempo" },
        ]}
        valor={visao}
        aoMudar={setVisao}
        className="self-start"
      />
      {visao === "registro" ? <Registro p={p} /> : <TrajetoriaDaPessoa pessoaId={p.id} />}
    </div>
  );
}

function Registro({ p }: { p: PessoaPerfil }) {
  const [correcoes, setCorrecoes] = useState(false);
  const eventos = p.historico.filter((h) => correcoes || h.acao !== "correcao");
  const ocultas = p.historico.length - eventos.length;
  return (
    <section className="anima-item flex flex-col gap-4 rounded-3xl bg-superficie px-5 py-4 shadow-suave">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 className="text-xs font-semibold tracking-wide text-texto-fraco uppercase">Histórico</h2>
        <label className="flex items-center gap-2.5 text-sm text-texto-suave">
          Mostrar correções{ocultas > 0 && ` (${ocultas})`}
          <Interruptor rotulo="Mostrar correções" ligado={correcoes} aoMudar={setCorrecoes} />
        </label>
      </div>
      {eventos.length === 0 ? (
        <p className="py-4 text-center text-texto-suave">Nada registrado ainda.</p>
      ) : (
        <ol className="flex flex-col">
          {eventos.map((h) => (
            <li key={h.id} className="flex gap-4 border-t border-texto/6 py-3 first:border-t-0">
              <span className="w-26 shrink-0 font-medium tabular-nums">{formatarData(h.data)}</span>
              <span className="flex min-w-0 flex-col gap-0.5">
                <span className={cn(h.acao === "correcao" && "text-aviso", h.acao === "agendada" && "text-info")}>{descrever(h)}</span>
                {h.motivo && <span className="text-sm text-texto-suave">Motivo: {h.motivo}</span>}
                <span className="text-xs text-texto-fraco">
                  Registrado em {formatarDataHora(h.registrado_em)}
                  {h.usuario && ` por ${h.usuario}`}
                </span>
              </span>
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}
