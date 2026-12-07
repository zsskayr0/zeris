import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useParams, useSearch } from "@tanstack/react-router";
import { ArrowLeft, ChevronDown, Copy, Ellipsis, Eye, UserRoundMinus } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useId, useRef, useState } from "react";
import { consultaEu } from "@/api/consultas";
import {
  type CampoA,
  chavesPessoas,
  consultaCargos,
  consultaEquipes,
  consultaPessoa,
  desligar,
  type EventoHistorico,
  type PessoaPerfil,
  revelarCpf,
  ROTULO_ESCALA,
  ROTULO_VINCULO,
  type Vigencia,
  type Vinculo,
} from "@/api/pessoas";
import { Avatar } from "@/componentes/Avatar";
import { type Agendamento, Calculado, CampoSimples, CampoVigencia, formatarReais, Linha } from "@/componentes/pessoas/edicao";
import { EtiquetaVinculo, SeloSituacao } from "@/componentes/pessoas/etiquetas";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Interruptor } from "@/componentes/ui/interruptor";
import { ItemMenu, Menu } from "@/componentes/ui/menu";
import { formatarData, formatarDataCurta, hoje, idade, tempoEntre } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { formatarDataHora } from "@/lib/formato";
import { cn } from "@/lib/utils";

type Aba = "geral" | "dados" | "vinculo" | "historico";
const ABAS: Array<{ id: Aba; rotulo: string }> = [
  { id: "geral", rotulo: "Visão geral" },
  { id: "dados", rotulo: "Dados" },
  { id: "vinculo", rotulo: "Vínculo e contrato" },
  { id: "historico", rotulo: "Histórico" },
];

const vigenteEm = <T,>(lista: Vigencia<T>[], d: string) => lista.find((x) => x.inicio <= d && (x.fim === null || d < x.fim));
const futuras = <T,>(lista: Vigencia<T>[], d: string) => lista.filter((x) => x.inicio > d);

/** O vínculo que importa hoje: o aberto; senão, o mais recente. */
function vinculoAtual(p: PessoaPerfil): Vinculo | undefined {
  return p.vinculos.find((v) => v.encerramento === null) ?? p.vinculos[0];
}

const ordinal = (n: number) => `${n}º`;

/** Perfil da pessoa (ZERIS-FRONTEND §3.3): cabeçalho, ações e as abas da F1. */
export function TelaPessoa() {
  const { id } = useParams({ strict: false }) as { id: string };
  const busca = useSearch({ strict: false }) as { aba?: Aba; em?: string };
  const navigate = useNavigate();
  const pessoa = useQuery(consultaPessoa(id));
  const { data: eu } = useQuery(consultaEu);
  const podeEditar = eu?.capacidades.editar_dados === true;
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
      <Cabecalho p={p} podeEditar={podeEditar} />
      <Abas
        atual={aba}
        aoMudar={(a) => void navigate({ to: "/pessoas/$id", params: { id }, search: (s: object) => ({ ...s, aba: a === "geral" ? undefined : a }), replace: true } as never)}
      >
        {aba === "geral" && <VisaoGeral p={p} podeEditar={podeEditar} />}
        {aba === "dados" && <Dados p={p} podeEditar={podeEditar} />}
        {aba === "vinculo" && <Vinculos p={p} podeEditar={podeEditar} />}
        {aba === "historico" && <Historico p={p} />}
      </Abas>
    </div>
  );
}

function Cabecalho({ p, podeEditar }: { p: PessoaPerfil; podeEditar: boolean }) {
  const avisar = useAvisar();
  const [desligando, setDesligando] = useState(false);
  const hj = hoje();
  const v = vinculoAtual(p);
  const cargo = v && (vigenteEm(v.cargo, v.encerramento ?? hj) ?? v.cargo.at(-1));
  const escala = v && (vigenteEm(v.escala, v.encerramento ?? hj) ?? v.escala.at(-1));
  const aberto = v && v.encerramento === null;
  const inicio = v?.inicio;
  return (
    <header className="flex flex-wrap items-start gap-x-4 gap-y-3">
      <Avatar nome={p.nome} login={p.id} matiz={null} simbolo={null} className="size-12 shrink-0 text-base sm:size-16 sm:text-xl" />
      <div className="flex min-w-0 flex-1 flex-col gap-1.5">
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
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
          {escala && !escala.valor.equipe && ` · ${ROTULO_ESCALA[escala.valor.tipo]}`}
        </p>
        <p className="text-sm text-texto-fraco">
          {inicio && aberto && <>Na casa há {tempoEntre(inicio, hj)}</>}
          {v && !aberto && v.encerramento && <>Desligamento em {formatarData(v.encerramento)}</>}
          {v && v.numero > 1 && (
            <>
              {" · "}
              {ordinal(v.numero)} vínculo{v.inicio && ` (readmissão em ${v.inicio.slice(5, 7)}/${v.inicio.slice(0, 4)})`}
            </>
          )}
        </p>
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
        {podeEditar && aberto && v && (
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
            <ItemMenu perigo icone={<UserRoundMinus className="size-4" />} aoEscolher={() => setDesligando(true)}>
              Desligar
            </ItemMenu>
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
  const [motivo, setMotivo] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);

  async function confirmar() {
    if (!motivo.trim()) return setErro("Informe o motivo do desligamento.");
    setSalvando(true);
    setErro(null);
    try {
      await desligar(vinculo.id, data, motivo.trim());
      void qc.invalidateQueries({ queryKey: chavesPessoas.todas });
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
        <CampoData rotulo="Último dia" valor={data} aoMudar={setData} atalhos={[{ rotulo: "Hoje", data: hoje() }]} />
        <Campo rotulo="Motivo" value={motivo} autoComplete="off" onChange={(e) => setMotivo(e.target.value)} erro={erro ?? undefined} />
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

/** Abas próprias (padrão ARIA): setas, Home e End trocam; a aba fica na URL. */
function Abas({ atual, aoMudar, children }: { atual: Aba; aoMudar: (a: Aba) => void; children: ReactNode }) {
  const id = useId();
  const lista = useRef<HTMLDivElement>(null);
  function teclas(e: KeyboardEvent) {
    const i = ABAS.findIndex((a) => a.id === atual);
    const destino = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: ABAS.length - 1 }[e.key];
    if (destino === undefined) return;
    e.preventDefault();
    const a = ABAS[(destino + ABAS.length) % ABAS.length]!;
    aoMudar(a.id);
    requestAnimationFrame(() => lista.current?.querySelector<HTMLElement>(`[data-aba="${a.id}"]`)?.focus());
  }
  return (
    <div className="flex flex-col gap-5">
      <div
        ref={lista}
        role="tablist"
        aria-label="Seções do perfil"
        onKeyDown={teclas}
        className="-mx-1 flex gap-1 overflow-x-auto px-1 pb-1"
      >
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

function Bloco({ titulo, children, className }: { titulo: string; children: ReactNode; className?: string }) {
  return (
    <section className={cn("anima-item rounded-3xl bg-superficie px-5 py-4 shadow-suave", className)}>
      <h2 className="mb-1 text-xs font-semibold tracking-wide text-texto-fraco uppercase">{titulo}</h2>
      <dl className="flex flex-col">{children}</dl>
    </section>
  );
}

/** Cargo, equipe e salário do vínculo (classe B), com as mudanças agendadas. */
function CamposDoVinculo({ p, v, podeEditar }: { p: PessoaPerfil; v: Vinculo; podeEditar: boolean }) {
  const { data: cargos } = useQuery(consultaCargos);
  const { data: equipes } = useQuery(consultaEquipes);
  const hj = hoje();
  const ref = v.encerramento && v.encerramento < hj ? v.encerramento : hj;
  const editavel = podeEditar && v.encerramento === null;
  const cargo = vigenteEm(v.cargo, ref);
  const escala = vigenteEm(v.escala, ref);
  const salario = vigenteEm(v.salario_excecao, ref);
  const agCargo: Agendamento[] = futuras(v.cargo, hj).map((x) => ({ rotulo: x.valor.nome, a_partir_de: x.inicio }));
  const agEscala: Agendamento[] = futuras(v.escala, hj).map((x) => ({ rotulo: x.valor.equipe?.codigo ?? "Sem equipe", a_partir_de: x.inicio }));
  return (
    <>
      <CampoVigencia
        rotulo="Cargo"
        campo="cargo"
        vinculoId={v.id}
        pessoaId={p.id}
        podeEditar={editavel}
        atual={cargo ? { valor: cargo.valor.id, rotulo: cargo.valor.nome } : null}
        desde={cargo?.inicio ?? null}
        agendadas={agCargo}
        opcoes={(cargos ?? []).map((c) => ({ valor: c.id, rotulo: c.nome }))}
      />
      <CampoVigencia
        rotulo="Equipe"
        rotuloNovo="Nova equipe"
        campo="escala"
        vinculoId={v.id}
        pessoaId={p.id}
        podeEditar={editavel}
        padrao="proximo_mes"
        atual={
          escala
            ? {
                valor: escala.valor.equipe?.id ?? "sem-equipe",
                rotulo: escala.valor.equipe ? (
                  <>
                    <span className="font-mono">{escala.valor.equipe.codigo}</span>
                    <span className="font-normal text-texto-suave"> · {ROTULO_ESCALA[escala.valor.tipo]}</span>
                  </>
                ) : (
                  ROTULO_ESCALA[escala.valor.tipo]
                ),
              }
            : null
        }
        desde={escala?.inicio ?? null}
        agendadas={agEscala}
        opcoes={[
          ...(equipes ?? []).map((e) => ({ valor: e.id, rotulo: e.codigo, descricao: `Plantão 12x36 · ${e.turno === "N" ? "noturno" : "diurno"}` })),
          { valor: "sem-equipe", rotulo: "Sem equipe", descricao: "Expediente 5x2" },
        ]}
      />
      {v.salario_efetivo && (
        <CampoVigencia
          rotulo="Salário"
          campo="salario"
          vinculoId={v.id}
          pessoaId={p.id}
          podeEditar={editavel}
          atual={{
            valor: String(v.salario_efetivo.valor_centavos),
            rotulo: (
              <>
                <span className="tabular-nums">{formatarReais(v.salario_efetivo.valor_centavos)}</span>
                <span className="font-normal text-texto-suave">
                  {" · "}
                  {v.salario_efetivo.origem === "individual" ? "individual" : "do cargo"}
                </span>
              </>
            ),
          }}
          desde={salario?.inicio ?? null}
          formatarValor={(c) => formatarReais(Number(c))}
        />
      )}
    </>
  );
}

function VisaoGeral({ p, podeEditar }: { p: PessoaPerfil; podeEditar: boolean }) {
  const v = vinculoAtual(p);
  const hj = hoje();
  const recentes = p.historico.filter((h) => h.acao !== "correcao" && h.data <= hj).slice(0, 4);
  return (
    <div className="grid gap-4 lg:grid-cols-5">
      <Bloco titulo="Situação atual" className="lg:col-span-3">
        <Calculado
          rotulo="Situação"
          valor={<SeloSituacao situacao={p.situacao} />}
          explicacao="Derivada dos vínculos: ativa enquanto houver um vínculo sem encerramento na data de hoje."
        />
        {v && <CamposDoVinculo p={p} v={v} podeEditar={podeEditar} />}
        {v?.inicio && v.encerramento === null && (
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

function Dados({ p, podeEditar }: { p: PessoaPerfil; podeEditar: boolean }) {
  const hj = hoje();
  const [cpf, setCpf] = useState<string | null>(null);
  const [erroCpf, setErroCpf] = useState<string | null>(null);
  const a = (campo: CampoA, rotulo: string, extra: Partial<Parameters<typeof CampoSimples>[0]> = {}) => (
    <CampoSimples pessoa={p} campo={campo} rotulo={rotulo} podeEditar={podeEditar} {...extra} />
  );
  return (
    <div className="grid gap-4 lg:grid-cols-2">
      <Bloco titulo="Pessoais">
        {a("nome", "Nome")}
        {a("nome_social", "Nome social")}
        {a("apelido", "Apelido")}
        {a("nascimento", "Nascimento", { tipo: "data", formatar: (d) => formatarData(d) })}
        {p.nascimento && (
          <Calculado rotulo="Idade" valor={`${idade(p.nascimento, hj)} anos`} explicacao={`Calculada pela data de nascimento (${formatarData(p.nascimento)}).`} />
        )}
      </Bloco>
      <Bloco titulo="Contato">
        {a("telefone", "Telefone", { tipo: "telefone" })}
        {a("email", "E-mail", { tipo: "email" })}
        {a("endereco", "Endereço")}
      </Bloco>
      <Bloco titulo="Identificação">
        <Linha rotulo="CPF">
          {cpf ? (
            <span className="font-mono tabular-nums">{cpf}</span>
          ) : p.cpf_mascarado ? (
            <span className="flex items-center gap-2">
              <span className="font-mono text-texto-suave tabular-nums">{p.cpf_mascarado}</span>
              <Botao
                variante="fantasma"
                tamanho="pequeno"
                onClick={() => {
                  setErroCpf(null);
                  revelarCpf(p.id)
                    .then((r) => setCpf(r.cpf))
                    .catch((e: unknown) => setErroCpf(mensagemDeErro(e)));
                }}
              >
                <Eye aria-hidden className="size-4" />
                Revelar
              </Botao>
            </span>
          ) : (
            <span className="text-texto-fraco">—</span>
          )}
          {erroCpf && <p role="alert" className="text-sm text-perigo">{erroCpf}</p>}
        </Linha>
        {a("rg", "RG")}
      </Bloco>
      <Bloco titulo="Bancário">
        <Linha rotulo="Banco">{p.banco?.banco ?? <span className="text-texto-fraco">—</span>}</Linha>
        <Linha rotulo="Agência">
          <span className="tabular-nums">{p.banco?.agencia ?? "—"}</span>
        </Linha>
        <Linha rotulo="Conta">
          <span className="tabular-nums">{p.banco?.conta ?? "—"}</span>
        </Linha>
        <Linha rotulo="PIX">{p.banco?.pix ?? <span className="text-texto-fraco">—</span>}</Linha>
      </Bloco>
      <Bloco titulo="Observação" className="lg:col-span-2">
        {a("observacao", "Observação", { vazio: "Adicionar uma observação" })}
      </Bloco>
    </div>
  );
}

function Vinculos({ p, podeEditar }: { p: PessoaPerfil; podeEditar: boolean }) {
  const atual = vinculoAtual(p);
  const [abertos, setAbertos] = useState<string[]>(atual ? [atual.id] : []);
  return (
    <div className="flex flex-col gap-3">
      {p.vinculos.map((v) => {
        const aberto = abertos.includes(v.id);
        const idCorpo = `vinculo-${v.id}`;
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
                <EtiquetaVinculo tipo={v.tipo} />
                <span className="text-sm text-texto-suave tabular-nums">
                  {v.inicio ? formatarData(v.inicio) : "sem data de início"} –{" "}
                  {v.encerramento ? formatarData(v.encerramento) : v.encerramento_desconhecido ? "encerramento desconhecido" : "em aberto"}
                </span>
                <ChevronDown aria-hidden className={cn("ml-auto size-5 text-texto-fraco transition-transform duration-200", aberto && "rotate-180")} />
              </button>
            </h2>
            {aberto && (
              <div id={idCorpo} className="anima-painel grid gap-x-8 px-5 pb-5 lg:grid-cols-2">
                <dl className="flex flex-col">
                  <Linha rotulo="Tipo">{ROTULO_VINCULO[v.tipo]}</Linha>
                  <Linha rotulo="Início">
                    <span className="tabular-nums">{formatarData(v.inicio)}</span>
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
                  <Linha rotulo="Matrícula">{v.matricula ?? <span className="text-texto-fraco">—</span>}</Linha>
                  <CamposDoVinculo p={p} v={v} podeEditar={podeEditar} />
                </dl>
                <div className="flex flex-col gap-4 pt-2">
                  <Trilha titulo="Cargos" fimVinculo={v.encerramento} itens={v.cargo.map((x) => ({ id: x.id, inicio: x.inicio, fim: x.fim, texto: x.valor.nome }))} />
                  <Trilha
                    titulo="Escala e equipe"
                    fimVinculo={v.encerramento}
                    itens={v.escala.map((x) => ({
                      id: x.id,
                      inicio: x.inicio,
                      fim: x.fim,
                      texto: x.valor.equipe ? `${x.valor.equipe.codigo} · ${ROTULO_ESCALA[x.valor.tipo]}` : ROTULO_ESCALA[x.valor.tipo],
                    }))}
                  />
                  {v.salario_excecao.length > 0 && (
                    <Trilha
                      titulo="Salário individual"
                      fimVinculo={v.encerramento}
                      itens={v.salario_excecao.map((x) => ({ id: x.id, inicio: x.inicio, fim: x.fim, texto: formatarReais(x.valor.valor_centavos) }))}
                    />
                  )}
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
  fimVinculo = null,
}: {
  titulo: string;
  itens: Array<{ id: string; inicio: string; fim: string | null; texto: string }>;
  /** Último dia do vínculo (inclusive), se encerrado: a vigência aberta termina nele. */
  fimVinculo?: string | null;
}) {
  const hj = hoje();
  return (
    <div>
      <h3 className="mb-2 text-xs font-semibold tracking-wide text-texto-fraco uppercase">{titulo}</h3>
      <ol className="flex flex-col gap-1.5 border-l-2 border-texto/10 pl-4">
        {[...itens].reverse().map((x) => {
          const vigente = x.inicio <= hj && (x.fim === null || hj < x.fim) && (fimVinculo === null || hj <= fimVinculo);
          const agendada = x.inicio > hj;
          return (
            <li key={x.id} className="relative flex flex-wrap items-baseline gap-x-2">
              <span
                aria-hidden
                className={cn(
                  "absolute top-2 -left-5.25 size-2 rounded-full",
                  vigente ? "bg-primaria" : agendada ? "bg-info" : "bg-texto/25",
                )}
              />
              <span className={vigente ? "font-medium" : "text-texto-suave"}>{x.texto}</span>
              <span className="text-xs text-texto-fraco tabular-nums">
                {formatarDataCurta(x.inicio)} –{" "}
                {x.fim ? formatarDataCurta(diaAnterior(x.fim)) : fimVinculo ? formatarDataCurta(fimVinculo) : "hoje"}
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

const ROTULO_CAMPO: Record<string, string> = {
  cargo: "Cargo",
  escala: "Equipe",
  salario: "Salário individual",
  nome: "Nome",
  nome_social: "Nome social",
  apelido: "Apelido",
  telefone: "Telefone",
  email: "E-mail",
  endereco: "Endereço",
  rg: "RG",
  nascimento: "Nascimento",
  observacao: "Observação",
};

function valorLegivel(campo: string, v: string | null): string {
  if (v === null) return "vazio";
  if (campo === "salario") return formatarReais(Number(v));
  if (campo === "nascimento") return formatarData(v);
  return v;
}

function descrever(h: EventoHistorico): string {
  const troca = `${ROTULO_CAMPO[h.campo] ?? h.campo}: ${valorLegivel(h.campo, h.antes)} → ${valorLegivel(h.campo, h.depois)}`;
  switch (h.acao) {
    case "criacao":
      return `Admissão · ${h.depois ?? ""}`;
    case "readmissao":
      return `Readmissão · ${h.depois ?? ""}`;
    case "desligamento":
      return "Desligamento";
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
                  Registrado em {formatarDataHora(h.registrado_em)} por {h.usuario}
                </span>
              </span>
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}
