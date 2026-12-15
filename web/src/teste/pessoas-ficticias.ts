// Pessoas FICTÍCIAS e um servidor falso das rotas de pessoas e cadastros (F1, fatia 1), para os testes e as prévias.
// Imita o contrato gerado (schema.d.ts): mesmas formas, mesmos códigos de erro. Nomes claramente inventados; CPF e
// telefone são gerados na execução (nada com formato de CPF/telefone no código).
// Sem o alias `@/`: as prévias com Playwright empacotam este arquivo com o esbuild e o rodam no Node.
import type {
  Agendada,
  Candidato,
  Cargo,
  Equipe,
  Escala,
  EventoHistorico,
  LinhaEscala,
  LinhaSalario,
  NovaPessoa,
  PessoaLinha,
  PessoaPerfil,
  Readmissao,
  Situacao,
  TipoVinculo,
  ValorEscala,
  Vinculo,
} from "../api/pessoas";
import type { Feriado, LinhaLider } from "../api/escala";
import { rotasEscala } from "./escala-ficticia";
import { type BancoApuracao, criarBancoApuracao, rotasApuracao } from "./apuracao-ficticia";
import { type BancoFechamento, criarBancoFechamento, rotasFechamento } from "./fechamento-ficticio";
import { type BancoPagamentos, criarBancoPagamentos, rotasPagamentos } from "./pagamentos-ficticios";
import {
  afastadoEm,
  alvoFicha,
  cadastrosFicha,
  type CamposFichaPessoa,
  type CamposFichaVinculo,
  completarPerfil,
  type FichaInterna,
  type FichaVinculoInterna,
  fichaVazia,
  fichaVinculoVazia,
  type LinhaCargoInterna,
  lerValorFicha,
  MUNICIPIOS_FICTICIOS,
  type PerfilBase,
  preencherFichas,
  rotasFicha,
} from "./ficha-ficticia";

export type Resposta = { status: number; corpo?: unknown };
export type Manipulador = (req: Request, p: Record<string, string>) => Resposta | Promise<Resposta>;
type Papel = "direcao" | "administrativo" | "consulta";

type VinculoInterno = Omit<Vinculo, "salario_efetivo" | "situacao" | "versoes" | "cargo" | CamposFichaVinculo> & {
  cargo: LinhaCargoInterna[];
  versoes: { cargo: number; escala: number; salario: number };
  /** Campos da fatia 1b (ficha-ficticia.ts). */
  ficha?: FichaVinculoInterna;
};
type Bancario = {
  banco: string | null;
  agencia: string | null;
  conta: string | null;
  pix_chave: string | null;
  conta_situacao: string | null;
};
type PessoaInterna = Omit<
  PessoaPerfil,
  "cpf_mascarado" | "situacao" | "vinculos" | "bancario" | "visivel" | "historico" | "matricula" | "matriculas" | CamposFichaPessoa
> & {
  cpf: string | null;
  bancario: Bancario | null;
  vinculos: VinculoInterno[];
  /** Última gravação de cada campo classe A: a versão gerada, quem e quando (para o conflito por campo). */
  ultimas: Record<string, { versao: number; por: string; em: string }>;
  /** Eventos que não saem das vigências: cadastro, correções e alterações de campos simples. */
  extras: EventoHistorico[];
  /** Ficha completa da fatia 1b (ficha-ficticia.ts). */
  ficha?: FichaInterna;
};
type CargoInterno = Omit<Cargo, "em_uso" | "salario_centavos" | "versao_salarios"> & { versao: number };
type EquipeInterna = Omit<Equipe, "em_uso" | "ancora" | "versao_ancoras" | "lider" | "lideres" | "versao_lideres"> & {
  versao: number;
  lideres: LinhaLider[];
  versaoLideres: number;
};
export type Banco = {
  hoje: string;
  pessoas: PessoaInterna[];
  cargos: CargoInterno[];
  equipes: EquipeInterna[];
  /** Feriados cadastrados pela Direção (F1, fatia 2). */
  feriados: Feriado[];
  seq: number;
  /** Matrículas em uso, inclusive de vínculos encerrados; a correção libera o número anterior. */
  matriculasUsadas: number[];
  /** F3, fatia 1 (pagamentos-ficticios.ts); criado na primeira chamada das rotas. */
  pagamentos?: BancoPagamentos;
  /** F3, fatia 2 (apuracao-ficticia.ts); criado na primeira chamada das rotas. */
  apuracao?: BancoApuracao;
  /** F3, fatia 3 (fechamento-ficticio.ts). */
  fechamento?: BancoFechamento;
} & ReturnType<typeof cadastrosFicha>;

const NOMES = [
  "Alice Fictícia",
  "Bruno Exemplo",
  "Carla Modelo",
  "Davi Amostra",
  "Elisa Simulada",
  "Fábio Imaginário",
  "Gabriela Sintética",
  "Hugo Fictício",
  "Isabel Exemplo",
  "Joaquim Modelo",
  "Karina Amostra",
  "Lauro Simulado",
  "Marina Imaginária",
  "Nelson Sintético",
  "Olívia Fictícia",
  "Paulo Exemplo",
  "Quitéria Modelo",
  "Rafael Amostra",
  "Sônia Simulada",
  "Tiago Imaginário",
  "Úrsula Sintética",
  "Vera Fictícia",
  "Wagner Exemplo",
  "Yara Modelo",
  "Zélia Amostra",
  "Bianca Simulada",
  "Caio Imaginário",
  "Denise Sintética",
  "Edson Fictício",
  "Flávia Exemplo",
];
const APELIDOS: Record<number, string> = {
  3: "Davizinho",
  11: "Lau",
  16: "Quita",
  22: "Waguinho",
};
const ROTULO_TIPO: Record<TipoVinculo, string> = {
  clt: "CLT",
  informal: "Informal",
  contrato: "Contrato",
  externo_extra: "Externo",
};
const ROTULO_ESCALA = {
  plantao_12x36: "Plantão 12x36",
  expediente_5x2: "Expediente 5x2",
  jornada_programada: "Jornada programada",
} as const;

/** Gerador determinístico (mesmas pessoas em todo teste e prévia). */
function aleatorio(semente: number) {
  let s = semente >>> 0;
  return () => {
    s = (s * 1664525 + 1013904223) >>> 0;
    return s / 2 ** 32;
  };
}

function digitosCpf(r: () => number): string {
  const d = Array.from({ length: 9 }, () => Math.floor(r() * 10));
  for (const n of [9, 10]) {
    const soma = d.reduce((t, x, i) => t + x * (n + 1 - i), 0);
    const resto = (soma * 10) % 11;
    d.push(resto === 10 ? 0 : resto);
  }
  return d.join("");
}

function telefone(r: () => number): string {
  const n = () => Math.floor(r() * 10);
  const parte = (k: number) => Array.from({ length: k }, n).join("");
  return ["(", "6", "7", ") ", "9", parte(4), "-", parte(4)].join("");
}

/** Como o servidor: `•••.•••.•••-NN`. */
export function mascararCpf(cpf: string | null): string | null {
  return cpf ? `•••.•••.•••-${cpf.slice(9)}` : null;
}

const mascararTexto = (t: string | null) => (t ? `••••${t.slice(-2)}` : null);

function data(a: number, m: number, d: number) {
  return `${a}-${String(m).padStart(2, "0")}-${String(d).padStart(2, "0")}`;
}

function somarDias(d: string, n: number): string {
  const t = new Date(`${d}T12:00:00Z`);
  t.setUTCDate(t.getUTCDate() + n);
  return t.toISOString().slice(0, 10);
}

const br = (d: string) => `${d.slice(8, 10)}/${d.slice(5, 7)}/${d.slice(0, 4)}`;
const reais = (c: number) => `R$ ${(c / 100).toFixed(2).replace(".", ",")}`;

function cargosIniciais(): CargoInterno[] {
  const c = (id: string, nome: string, salario: number | null, ativo = true, padroes: CargoInterno["padroes"] = {}): CargoInterno => ({
    id,
    nome,
    ativo,
    padroes,
    salarios:
      salario === null
        ? []
        : [
            {
              id: `cs-${id}`,
              inicio: "2025-01-01",
              fim: null,
              valor_centavos: salario,
            },
          ],
    versao: 1,
  });
  return [
    c("c-cuidador", "Cuidador(a) de idosos", 210_000, true, {
      codigo: "13",
      ordem: 20,
      vinculo_padrao: "clt",
      regime: "plantao_12x36",
      dias_trabalho: "Dias alternados",
      hora_inicio: "07:00",
      hora_fim: "19:00",
      carga_horaria: { minutos: 180 * 60, unidade: "mensal" },
    }),
    c("c-tecnico", "Técnico(a) de enfermagem", 290_000, true, { codigo: "10", ordem: 10, vinculo_padrao: "clt", regime: "plantao_12x36" }),
    c("c-enfermeiro", "Enfermeiro(a)", 480_000),
    c("c-cozinha", "Cozinheiro(a)", 200_000, true, {
      codigo: "21",
      ordem: 30,
      vinculo_padrao: "clt",
      regime: "expediente_5x2",
      dias_trabalho: "Segunda a Sexta",
      hora_inicio: "06:00",
      hora_fim: "15:48",
      carga_horaria: { minutos: 44 * 60, unidade: "semanal" },
    }),
    c("c-limpeza", "Auxiliar de limpeza", 180_000),
    c("c-lavanderia", "Auxiliar de lavanderia", 180_000),
    c("c-fisio", "Fisioterapeuta", null, true, { vinculo_padrao: "contrato", regime: "jornada_programada", dias_trabalho: "Primeira quinta do mês" }),
    c("c-porteiro", "Porteiro(a)", 170_000, false),
  ];
}

function equipesIniciais(): EquipeInterna[] {
  const e = (id: string, codigo: string, turno: "D" | "N", ancora: string): EquipeInterna => ({
    id,
    codigo,
    nome: null,
    turno,
    hora_inicio: turno === "D" ? "07:00" : "19:00",
    hora_fim: turno === "D" ? "19:00" : "07:00",
    ciclo: "12x36",
    ativa: true,
    ancoras: [{ id: `ea-${id}`, inicio: "2025-01-01", fim: null, data_ancora: ancora }],
    versao: 1,
    lideres: [],
    versaoLideres: 1,
  });
  return [
    e("e-pl1d", "PL1D", "D", "2025-01-01"),
    e("e-pl2d", "PL2D", "D", "2025-01-02"),
    e("e-pl1n", "PL1N", "N", "2025-01-01"),
    e("e-pl2n", "PL2N", "N", "2025-01-02"),
  ];
}

/** Um banco novo, com ~30 pessoas e histórico variado: mudanças, correção, agendada, desligados, readmitida, externos. */
export function criarBanco(hoje = "2026-12-07"): Banco {
  const r = aleatorio(20261207);
  const cargos = cargosIniciais();
  const equipes = equipesIniciais();
  const banco: Banco = { hoje, pessoas: [], cargos, equipes, feriados: [], seq: 100, matriculasUsadas: [], ...cadastrosFicha() };
  const refCargo = (id: string) => ({
    id,
    nome: cargos.find((c) => c.id === id)!.nome,
  });

  banco.pessoas = NOMES.map((nome, i) => {
    const id = `p-${String(i + 1).padStart(2, "0")}`;
    const externo = i >= 26;
    const tipo: TipoVinculo = externo ? "externo_extra" : i % 9 === 4 ? "informal" : i === 7 ? "contrato" : "clt";
    const cargoId =
      tipo === "contrato"
        ? "c-fisio"
        : (["c-cuidador", "c-cuidador", "c-cuidador", "c-tecnico", "c-cozinha", "c-limpeza", "c-lavanderia", "c-enfermeiro"] as const)[i % 8]!;
    const equipeId = ["c-cuidador", "c-tecnico"].includes(cargoId) ? equipes[i % 4]!.id : null;
    const inicio = externo ? null : data(2019 + (i % 7), 1 + ((i * 5) % 12), 1 + ((i * 7) % 27));
    const v: VinculoInterno = {
      id: `v-${id}-1`,
      tipo,
      numero: 1,
      matricula: null,
      inicio,
      encerramento: null,
      encerramento_desconhecido: false,
      ultima_informacao: null,
      motivo_encerramento: null,
      codigo_contabilidade: externo ? null : String(1000 + i),
      especialidade: tipo === "contrato" ? "Fisioterapia" : null,
      cargo: externo
        ? []
        : [
            {
              id: `vc-${id}-1`,
              inicio: inicio!,
              fim: null,
              valor: refCargo(cargoId),
            },
          ],
      escala: externo
        ? []
        : [
            {
              id: `ve-${id}-1`,
              inicio: inicio!,
              fim: null,
              valor: escalaDe(banco, equipeId ? { tipo: "plantao_12x36", equipe_id: equipeId } : { tipo: "expediente_5x2", turno: "D" }),
            },
          ],
      salario_excecao: [],
      versoes: { cargo: 1, escala: 1, salario: 1 },
    };
    const nasc = data(1962 + Math.floor(r() * 40), 1 + Math.floor(r() * 12), 1 + Math.floor(r() * 28));
    const p: PessoaInterna = {
      id,
      versao: 1,
      nome,
      nome_social: null,
      apelido: APELIDOS[i] ?? null,
      nascimento: externo ? null : nasc,
      cpf: externo && i % 2 === 0 ? null : digitosCpf(r),
      rg: null,
      telefone: telefone(r),
      email: externo ? null : `${nome.split(" ")[0]!.toLocaleLowerCase("pt-BR").normalize("NFD").replace(/\p{M}/gu, "")}@exemplo.invalid`,
      endereco: externo ? null : `Rua Fictícia, ${10 + i * 7} — Bairro Exemplo`,
      bancario: externo
        ? {
            banco: null,
            agencia: null,
            conta: null,
            pix_chave: `pix-ficticio-${i}`,
            conta_situacao: null,
          }
        : {
            banco: "Banco Exemplo",
            agencia: String(1000 + i * 3),
            conta: `${20000 + i * 17}-${i % 10}`,
            pix_chave: null,
            conta_situacao: null,
          },
      observacao: null,
      vinculos: [v],
      ultimas: {},
      extras: [],
    };
    return p;
  });

  const p = (n: number) => banco.pessoas[n - 1]!;
  const v1 = (n: number) => p(n).vinculos[0]!;

  // Promoção: cuidadora que virou técnica em 01/06/2026.
  mudarLinha(v1(1).cargo, "2026-06-01", { valor: refCargo("c-tecnico") });
  // Troca de equipe em 01/09/2026.
  mudarLinha(v1(2).escala, "2026-09-01", {
    valor: escalaDe(banco, { tipo: "plantao_12x36", equipe_id: "e-pl2n" }),
  });
  // Mudança agendada (futura): cargo a partir de 01/01/2027.
  mudarLinha(v1(3).cargo, "2027-01-01", { valor: refCargo("c-tecnico") });
  // Salário individual (exceção rara).
  v1(4).salario_excecao.push({
    id: "vs-4",
    inicio: "2026-03-01",
    fim: null,
    valor_centavos: 310_000,
    motivo: "Acordo individual",
  });
  // Desligados.
  for (const [n, fim] of [
    [10, "2026-04-30"],
    [17, "2025-11-15"],
    [21, "2026-10-31"],
  ] as const) {
    encerrar(v1(n), fim, "Pedido de demissão");
  }
  // Legado: encerramento em data desconhecida (última informação em 30/06/2025).
  const legado = v1(24);
  legado.encerramento_desconhecido = true;
  legado.ultima_informacao = "2025-06-30";
  legado.motivo_encerramento = null;
  for (const l of [...legado.cargo, ...legado.escala]) l.fim = "2025-07-01";
  // Readmitida: primeiro vínculo de 2019 a 2021, novo desde 03/2026.
  const vr = v1(6);
  vr.inicio = "2019-02-04";
  vr.cargo[0]!.inicio = vr.inicio;
  vr.escala[0]!.inicio = vr.inicio;
  encerrar(vr, "2021-08-31", "Fim de contrato");
  p(6).vinculos.unshift({
    ...structuredClone(vr),
    id: "v-p-06-2",
    numero: 2,
    inicio: "2026-03-02",
    encerramento: null,
    motivo_encerramento: null,
    cargo: [
      {
        id: "vc-p-06-2",
        inicio: "2026-03-02",
        fim: null,
        valor: refCargo("c-cuidador"),
      },
    ],
    escala: [
      {
        id: "ve-p-06-2",
        inicio: "2026-03-02",
        fim: null,
        valor: escalaDe(banco, { tipo: "plantao_12x36", equipe_id: "e-pl1d" }),
      },
    ],
  });
  // Matrícula por vínculo (D29), numerada pela admissão, como a migração faz; um externo fica sem número.
  const todos = banco.pessoas.flatMap((x, i) => x.vinculos.map((v) => ({ v, i })));
  todos.sort((a, c) => (a.v.inicio ?? "9999").localeCompare(c.v.inicio ?? "9999") || a.i - c.i);
  let n = 0;
  for (const { v, i } of todos) if (!(v.tipo === "externo_extra" && i % 2 === 1)) v.matricula = ++n;
  banco.matriculasUsadas = todos.flatMap(({ v }) => (v.matricula == null ? [] : [v.matricula]));
  preencherFichas(banco);
  // Líderes (F1, fatia 2): uma troca no PL1D, e o PL2N fica sem líder.
  const lider = (equipe: string, pessoa: string, inicio: string, fim: string | null): LinhaLider => ({
    id: `el-${equipe}-${inicio}`,
    inicio,
    fim,
    pessoa_id: pessoa,
    nome: banco.pessoas.find((x) => x.id === pessoa)!.nome,
  });
  const eq = (id: string) => banco.equipes.find((e) => e.id === id)!;
  eq("e-pl1d").lideres = [lider("e-pl1d", "p-09", "2025-01-01", "2026-03-01"), lider("e-pl1d", "p-01", "2026-03-01", null)];
  eq("e-pl2d").lideres = [lider("e-pl2d", "p-02", "2025-01-01", null)];
  eq("e-pl1n").lideres = [lider("e-pl1n", "p-03", "2025-01-01", null)];
  // Um feriado de exemplo, marcado como tal.
  banco.feriados = [{ id: "fe-exemplo", data: "2026-12-25", nome: "Feriado de exemplo", abrangencia: "municipal", tipo: "feriado", versao: 1 }];
  return banco;
}

/** Maior número em uso + 1 (GET /matriculas/sugestao). */
export function proximaMatricula(b: Banco): number {
  return Math.max(0, ...b.matriculasUsadas) + 1;
}

function escalaDe(b: Banco, v: ValorEscala): Escala {
  const e = v.equipe_id ? b.equipes.find((x) => x.id === v.equipe_id) : undefined;
  return e
    ? {
        tipo: v.tipo,
        equipe: { id: e.id, codigo: e.codigo, turno: e.turno },
        turno: e.turno,
      }
    : { tipo: v.tipo, equipe: null, turno: v.turno ?? null };
}

function textoEscala(e: Escala): string {
  if (e.equipe) return `${ROTULO_ESCALA[e.tipo]} · ${e.equipe.codigo}`;
  return e.turno ? `${ROTULO_ESCALA[e.tipo]} · ${e.turno === "N" ? "noturno" : "diurno"}` : ROTULO_ESCALA[e.tipo];
}

type Linha = { id: string; inicio?: string | null; fim?: string | null };

/** Mudança: fecha a vigência aberta na véspera e abre outra (vigência `[inicio, fim)`, `fim` = 1º dia fora). */
function mudarLinha<L extends Linha>(lista: L[], aPartirDe: string, resto: Omit<L, "id" | "inicio" | "fim">) {
  const aberta = vigenteEm(lista, aPartirDe) ?? lista.at(-1);
  const fimAntigo = aberta?.fim ?? null;
  if (aberta) aberta.fim = aPartirDe;
  lista.push({
    ...resto,
    id: `vg-${lista.length}-${aPartirDe}`,
    inicio: aPartirDe,
    fim: fimAntigo,
  } as L);
  lista.sort((a, b) => (a.inicio ?? "").localeCompare(b.inicio ?? ""));
}

function vigenteEm<L extends Linha>(lista: L[], d: string): L | undefined {
  return lista.find((x) => (x.inicio == null || x.inicio <= d) && (x.fim == null || d < x.fim));
}

function encerrar(v: VinculoInterno, ultimoDia: string, motivo: string | null) {
  v.encerramento = ultimoDia;
  v.motivo_encerramento = motivo;
  const fim = somarDias(ultimoDia, 1);
  for (const l of [...v.cargo, ...v.escala, ...v.salario_excecao]) if (l.fim == null || l.fim > fim) l.fim = fim;
}

const aberto = (v: VinculoInterno) => v.encerramento == null && !v.encerramento_desconhecido;

/** Igual ao domínio: antes do início, nada; encerrado depois do último dia; desconhecido depois da última informação. */
function situacaoDoVinculo(v: VinculoInterno, d: string): Situacao | null {
  if (v.inicio && d < v.inicio) return null;
  const ativo = afastadoEm(v, d) ? "afastado" : "ativo";
  if (v.encerramento) return d > v.encerramento ? "desligado" : ativo;
  if (v.encerramento_desconhecido) return v.ultima_informacao && d <= v.ultima_informacao ? ativo : "desconhecida";
  return ativo;
}

const PRIORIDADE: Record<TipoVinculo, number> = {
  clt: 0,
  informal: 1,
  contrato: 2,
  externo_extra: 3,
};

/** Vínculo principal em `d`: o ativo (por prioridade de tipo); senão o encerrado mais recente; senão o próximo. */
function principal(p: PessoaInterna, d: string): { v: VinculoInterno; s: Situacao | null } | undefined {
  // Do mais recente ao mais antigo.
  const com = [...p.vinculos].sort((a, b) => b.numero - a.numero).map((v) => ({ v, s: situacaoDoVinculo(v, d) }));
  const ativos = com.filter((x) => x.s === "ativo").sort((a, b) => PRIORIDADE[a.v.tipo] - PRIORIDADE[b.v.tipo]);
  return ativos[0] ?? com.find((x) => x.s !== null) ?? com.at(-1);
}

/** Data de referência dentro do vínculo (o último dia, se já acabou; o início, se ainda não começou). */
function dataRef(v: VinculoInterno, d: string): string {
  let r = d;
  const fim = v.encerramento ?? (v.encerramento_desconhecido ? v.ultima_informacao : null);
  if (fim && r > fim) r = fim;
  if (v.inicio && r < v.inicio) r = v.inicio;
  return r;
}

function visibilidade(papel: Papel) {
  const tudo = papel !== "consulta";
  return { pessoal: tudo, remuneracao: tudo, bancario: tudo };
}

function agendadasDe(v: VinculoInterno, d: string, remuneracao: boolean): Agendada[] {
  return [
    ...v.cargo
      .filter((x) => (x.inicio ?? "") > d)
      .map((x) => ({
        campo: "cargo",
        valor: x.valor.nome,
        a_partir_de: x.inicio!,
      })),
    ...v.escala
      .filter((x) => (x.inicio ?? "") > d)
      .map((x) => ({
        campo: "escala",
        valor: textoEscala(x.valor),
        a_partir_de: x.inicio!,
      })),
    ...(remuneracao
      ? v.salario_excecao
          .filter((x) => (x.inicio ?? "") > d)
          .map((x) => ({
            campo: "salario_individual",
            valor: reais(x.valor_centavos),
            a_partir_de: x.inicio!,
          }))
      : []),
  ].sort((a, b) => a.a_partir_de.localeCompare(b.a_partir_de));
}

export function linha(p: PessoaInterna, d: string, papel: Papel = "administrativo"): PessoaLinha {
  const vis = visibilidade(papel);
  const pr = principal(p, d);
  const v = pr?.v;
  const ref = v ? dataRef(v, d) : d;
  const escala = v && vigenteEm(v.escala, ref);
  return {
    id: p.id,
    matricula: v?.matricula ?? null,
    nome: p.nome,
    apelido: p.apelido ?? null,
    situacao: pr?.s ?? null,
    ...(pr?.s === "afastado" ? { afastamento: { tipo: "Afastamento por doença", inicio: "2026-12-01", fim: null } } : {}),
    a_confirmar: v && v.tipo !== "externo_extra" && !v.inicio ? ["admissao"] : [],
    vinculo: v
      ? {
          id: v.id,
          tipo: v.tipo,
          inicio: v.inicio ?? null,
          encerramento: v.encerramento ?? null,
          encerramento_desconhecido: v.encerramento_desconhecido,
          numero: v.numero,
        }
      : null,
    cargo: (v && vigenteEm(v.cargo, ref)?.valor) ?? null,
    equipe: escala?.valor.equipe ?? null,
    telefone: p.telefone ?? null,
    nascimento: vis.pessoal ? (p.nascimento ?? null) : null,
    cpf_mascarado: vis.pessoal ? mascararCpf(p.cpf) : null,
    agendadas: v ? agendadasDe(v, d, vis.remuneracao) : [],
  };
}

function salarioDoCargo(b: Banco, cargoId: string | undefined, d: string): number | null {
  const c = b.cargos.find((x) => x.id === cargoId);
  return (c && vigenteEm(c.salarios, d)?.valor_centavos) ?? null;
}

export function perfil(b: Banco, p: PessoaInterna, papel: Papel = "administrativo"): PessoaPerfil {
  const vis = visibilidade(papel);
  const pessoal = <T>(x: T) => (vis.pessoal ? x : null);
  const ordem = [...p.vinculos].sort((a, b2) => b2.numero - a.numero);
  return completarPerfil(b, p, base(), papel);
  function base(): PerfilBase {
  return {
    id: p.id,
    versao: p.versao,
    matricula: principal(p, b.hoje)?.v.matricula ?? null,
    matriculas: ordem.flatMap((v) =>
      v.matricula == null
        ? []
        : [
            {
              vinculo_id: v.id,
              matricula: v.matricula,
              numero: v.numero,
              tipo: v.tipo,
              inicio: v.inicio ?? null,
              encerramento: v.encerramento ?? null,
              encerramento_desconhecido: v.encerramento_desconhecido,
              atual: v.id === principal(p, b.hoje)?.v.id,
            },
          ],
    ),
    nome: p.nome,
    nome_social: p.nome_social ?? null,
    apelido: p.apelido ?? null,
    telefone: p.telefone ?? null,
    nascimento: pessoal(p.nascimento ?? null),
    cpf_mascarado: pessoal(mascararCpf(p.cpf)),
    rg: pessoal(p.rg ?? null),
    email: pessoal(p.email ?? null),
    endereco: pessoal(p.endereco ?? null),
    observacao: pessoal(p.observacao ?? null),
    bancario:
      vis.bancario && p.bancario
        ? {
            ...p.bancario,
            agencia: mascararTexto(p.bancario.agencia),
            conta: mascararTexto(p.bancario.conta),
            pix_chave: mascararTexto(p.bancario.pix_chave),
          }
        : null,
    situacao: principal(p, b.hoje)?.s ?? null,
    vinculos: ordem.map((v) => {
      const ref = dataRef(v, b.hoje);
      const exc = vigenteEm(v.salario_excecao, ref);
      const doCargo = salarioDoCargo(b, vigenteEm(v.cargo, ref)?.valor.id, ref);
      const { versoes, ...resto } = v;
      return {
        ...resto,
        situacao: situacaoDoVinculo(v, b.hoje),
        salario_excecao: vis.remuneracao ? v.salario_excecao : [],
        salario_efetivo: !vis.remuneracao
          ? null
          : exc
            ? {
                valor_centavos: exc.valor_centavos,
                origem: "individual" as const,
                em: ref,
              }
            : doCargo !== null
              ? { valor_centavos: doCargo, origem: "cargo" as const, em: ref }
              : null,
        versoes: {
          cargo: `c${versoes.cargo}`,
          escala: `e${versoes.escala}`,
          salario: `s${versoes.salario}`,
        },
      };
    }),
    historico: historicoDe(p, b.hoje, vis.remuneracao),
  };
  }
}

/** Linha do tempo derivada das vigências, mais os eventos avulsos; valores já prontos para ler, como no servidor. */
function historicoDe(p: PessoaInterna, hoje: string, remuneracao: boolean): EventoHistorico[] {
  const eventos: EventoHistorico[] = [];
  const reg = (d: string) => `${d}T13:00:00.000Z`;
  for (const v of p.vinculos) {
    if (v.inicio) {
      eventos.push({
        id: `h-${v.id}-a`,
        data: v.inicio,
        registrado_em: reg(v.inicio),
        acao: v.numero > 1 ? "readmissao" : "criacao",
        campo: "vinculo",
        antes: null,
        depois: ROTULO_TIPO[v.tipo],
        usuario: "Ana Sintética",
        motivo: null,
      });
    }
    const series = [
      ["cargo", v.cargo.map((l) => ({ ...l, texto: l.valor.nome }))],
      ["escala", v.escala.map((l) => ({ ...l, texto: textoEscala(l.valor) }))],
    ] as const;
    for (const [campo, lista] of series) {
      for (let i = 1; i < lista.length; i++) {
        eventos.push({
          id: `h-${lista[i]!.id}`,
          data: lista[i]!.inicio!,
          registrado_em: reg("2026-05-20"),
          acao: (lista[i]!.inicio ?? "") > hoje ? "agendada" : "mudanca",
          campo,
          antes: lista[i - 1]!.texto,
          depois: lista[i]!.texto,
          usuario: "Ana Sintética",
          motivo: null,
        });
      }
    }
    if (v.encerramento || v.encerramento_desconhecido) {
      const d = v.encerramento ?? v.ultima_informacao ?? v.inicio ?? hoje;
      eventos.push({
        id: `h-${v.id}-d`,
        data: d,
        registrado_em: reg(d),
        acao: "desligamento",
        campo: "vinculo",
        antes: null,
        depois: v.encerramento ? `Desligado (último dia ${br(v.encerramento)})` : "Encerramento em data desconhecida",
        usuario: "Ana Sintética",
        motivo: v.motivo_encerramento ?? null,
      });
    }
  }
  eventos.push(...p.extras.filter((e) => remuneracao || e.campo !== "salario_individual"));
  return eventos.sort((a, b) => b.data.localeCompare(a.data) || b.registrado_em.localeCompare(a.registrado_em));
}

/** "#12" ou "12" acha qualquer matrícula da pessoa, atual ou antiga (D29). */
function porMatricula(p: PessoaInterna, busca: string) {
  const m = /^#?(\d+)$/.exec(busca);
  return !!m && p.vinculos.some((v) => v.matricula === Number(m[1]));
}

/** Valor guardado como texto (sim/não e listas da ficha), para comparar e para o histórico. */
function texto(v: unknown): string | null {
  if (v == null) return null;
  if (typeof v === "boolean") return v ? "Sim" : "Não";
  if (Array.isArray(v)) return v.length ? v.join(", ") : null;
  return String(v);
}

function normalizar(t: string) {
  return t.normalize("NFD").replace(/\p{M}/gu, "").toLocaleLowerCase("pt-BR").trim();
}

const VISOES: Record<string, (l: PessoaLinha) => boolean> = {
  equipe_atual: (l) => l.situacao === "ativo" && l.vinculo?.tipo !== "externo_extra",
  afastados: (l) => l.situacao === "afastado",
  externos: (l) => l.situacao === "ativo" && l.vinculo?.tipo === "externo_extra",
  desligados: (l) => l.situacao === "desligado" || l.situacao === "desconhecida",
  todos: () => true,
};

function json(status: number, corpo?: unknown): Resposta {
  return { status, corpo };
}
const invalido = (mensagem: string) => json(422, { erro: "invalido", mensagem });
const formatarDataBr = (d: string) => `${d.slice(8, 10)}/${d.slice(5, 7)}/${d.slice(0, 4)}`;
/** Como o servidor: valer antes da admissão pede corrigir a admissão primeiro. */
export const antesDaAdmissao = (inicio: string, data: string) =>
  json(422, {
    erro: "antes_da_admissao",
    mensagem: `O vínculo começa em ${formatarDataBr(inicio)}; para valer a partir de ${formatarDataBr(data)}, corrija primeiro a data de admissão.`,
  });
const naoEncontrado = () => json(404, { erro: "nao_encontrado", mensagem: "não encontrado" });
const conflito = (erro: string, mensagem: string) => json(409, { erro, mensagem });

type Corpo<T> = T & Record<string, unknown>;

/** Rotas do servidor falso. As chaves usam `:param` para os segmentos variáveis. */
export function rotasPessoas(
  b: Banco,
  { usuario = "Ana Sintética", papel = "administrativo" }: { usuario?: string; papel?: Papel } = {},
): Record<string, Manipulador> {
  const achar = (id: string) => b.pessoas.find((p) => p.id === id);
  const acharVinculo = (id: string) => {
    for (const p of b.pessoas) {
      const v = p.vinculos.find((x) => x.id === id);
      if (v) return { p, v };
    }
    return undefined;
  };
  const extra = (p: PessoaInterna, e: Pick<EventoHistorico, "acao" | "campo" | "antes" | "depois" | "data" | "motivo">) => {
    p.extras.push({
      ...e,
      id: `hx-${++b.seq}`,
      registrado_em: new Date().toISOString(),
      usuario,
    });
  };
  const podeEditar = papel !== "consulta";
  const proibido = () => json(403, { erro: "proibido", mensagem: "sem permissão" });
  const codigoEmUso = (codigo: string | null | undefined, exceto: string | null) =>
    !!codigo?.trim() && b.cargos.some((x) => x.id !== exceto && x.padroes.codigo?.toLowerCase() === codigo.trim().toLowerCase());
  const cargoVista = (c: CargoInterno): Cargo => ({
    id: c.id,
    nome: c.nome,
    cbo: c.cbo ?? null,
    padroes: c.padroes,
    ativo: c.ativo,
    salario_centavos: papel === "consulta" ? null : salarioDoCargo(b, c.id, b.hoje),
    salarios: papel === "consulta" ? [] : c.salarios,
    versao_salarios: `cs${c.versao}`,
    em_uso: b.pessoas.filter((p) => p.vinculos.some((v) => v.cargo.some((l) => l.valor.id === c.id))).length,
  });
  const equipeVista = ({ versaoLideres, ...e }: EquipeInterna): Equipe => ({
    ...e,
    ancora: vigenteEm(e.ancoras, b.hoje)?.data_ancora ?? null,
    versao_ancoras: `ea${e.versao}`,
    lider: ((l) => (l ? { pessoa_id: l.pessoa_id, nome: l.nome } : null))(vigenteEm(e.lideres, b.hoje)),
    lideres: [...e.lideres].sort((x, y) => y.inicio.localeCompare(x.inicio)),
    versao_lideres: `el${versaoLideres}`,
    em_uso: b.pessoas.filter((p) => p.vinculos.some((v) => v.escala.some((l) => l.valor.equipe?.id === e.id))).length,
  });

  function novoVinculo(p: PessoaInterna, n: NovaPessoa | Readmissao, numero: number): VinculoInterno | Resposta {
    if (n.matricula != null && b.matriculasUsadas.includes(n.matricula))
      return conflito("matricula_em_uso", `a matrícula #${n.matricula} é de outro vínculo; sugestão: #${proximaMatricula(b)}`);
    if (n.matricula != null && !(n.matricula >= 0 && n.matricula <= 9_999_999)) return invalido("a matrícula vai de 0 a 9999999");
    if (n.tipo !== "externo_extra" && !n.inicio) return invalido("informe a data de início (admissão)");
    if (n.tipo === "contrato" && !n.especialidade?.trim()) return invalido("o contrato exige a especialidade");
    if (n.tipo === "externo_extra" && (n.cargo_id || n.tipo_escala)) return invalido("o vínculo externo não tem cargo, escala nem salário");
    if ((n.tipo === "clt" || n.tipo === "informal") && !n.cargo_id) return invalido("informe o cargo");
    if (n.tipo === "clt" && !n.tipo_escala) return invalido("informe a escala");
    if (n.tipo_escala === "plantao_12x36" && !n.equipe_id) return invalido("a escala 12x36 exige o plantão");
    if (n.tipo === "externo_extra" && (!p.telefone || !p.bancario?.pix_chave))
      return invalido("o externo precisa de telefone e chave de pagamento (PIX)");
    for (const a of p.vinculos.filter((x) => x.tipo === n.tipo)) {
      if (aberto(a)) return conflito("vinculo_aberto", "esta pessoa já tem um vínculo aberto deste tipo; encerre-o antes");
      const fim = a.encerramento ?? a.ultima_informacao;
      if (fim && n.inicio && n.inicio <= fim) return invalido(`o novo vínculo precisa começar depois do fim do anterior (${br(fim)})`);
    }
    const cargo = n.cargo_id ? b.cargos.find((c) => c.id === n.cargo_id) : undefined;
    if (n.cargo_id && !cargo?.ativo) return invalido("cargo inexistente");
    const inicio = n.inicio ?? null;
    const id = `v-${p.id}-${numero}`;
    const matricula = n.matricula ?? (n.tipo === "externo_extra" ? null : proximaMatricula(b));
    if (matricula != null) b.matriculasUsadas.push(matricula);
    return {
      id,
      tipo: n.tipo,
      numero,
      matricula,
      inicio,
      encerramento: null,
      encerramento_desconhecido: false,
      ultima_informacao: null,
      motivo_encerramento: null,
      codigo_contabilidade: n.codigo_contabilidade ?? null,
      especialidade: n.especialidade?.trim() || null,
      cargo:
        inicio && cargo
          ? [
              {
                id: `vc-${id}`,
                inicio,
                fim: null,
                valor: { id: cargo.id, nome: cargo.nome },
              },
            ]
          : [],
      escala:
        inicio && n.tipo_escala
          ? [
              {
                id: `ve-${id}`,
                inicio,
                fim: null,
                valor: escalaDe(b, {
                  tipo: n.tipo_escala,
                  equipe_id: n.equipe_id ?? null,
                  turno: n.turno ?? null,
                }),
              },
            ]
          : [],
      salario_excecao:
        inicio && n.salario_individual_centavos != null
          ? [
              {
                id: `vs-${id}`,
                inicio,
                fim: null,
                valor_centavos: n.salario_individual_centavos,
                motivo: null,
              },
            ]
          : [],
      versoes: { cargo: 1, escala: 1, salario: 1 },
      ficha: fichaVinculoVazia(inicio),
    };
  }

  function desligarVinculo(v: VinculoInterno, d: { data?: string | null; desconhecida?: boolean; motivo?: string | null }): Resposta | null {
    if (!aberto(v)) return conflito("vinculo_encerrado", "este vínculo já foi encerrado");
    if (d.desconhecida) {
      const ultima = [v.inicio, ...v.cargo.map((l) => l.inicio), ...v.escala.map((l) => l.inicio)].filter(Boolean).sort().at(-1) ?? null;
      v.encerramento_desconhecido = true;
      v.ultima_informacao = ultima;
      v.motivo_encerramento = d.motivo?.trim() || null;
      if (ultima) for (const l of [...v.cargo, ...v.escala, ...v.salario_excecao]) if (l.fim == null) l.fim = somarDias(ultima, 1);
      return null;
    }
    if (!d.data) return invalido("informe a data do desligamento ou marque como desconhecida");
    if (!d.motivo?.trim()) return invalido("o desligamento exige motivo");
    if (v.inicio && d.data < v.inicio) return invalido("o desligamento não pode ser antes da admissão");
    encerrar(v, d.data, d.motivo.trim());
    return null;
  }

  const ficha = rotasFicha(b, { papel, usuario, perfilDe: (id) => perfil(b, achar(id)!, papel) });
  const base: Record<string, Manipulador> = {
    "GET /api/v1/pessoas": (req) => {
      const u = new URL(req.url);
      const em = u.searchParams.get("em") ?? b.hoje;
      const visao = VISOES[u.searchParams.get("visao") ?? "equipe_atual"];
      if (!visao) return invalido("visão desconhecida");
      const busca = normalizar(u.searchParams.get("busca") ?? "");
      const vinculos = u.searchParams.getAll("vinculo");
      const equipes = u.searchParams.getAll("equipe");
      const situacoes = u.searchParams.getAll("situacao");
      const linhas = b.pessoas
        .filter((p) => !busca || normalizar(`${p.nome} ${p.nome_social ?? ""} ${p.apelido ?? ""}`).includes(busca) || porMatricula(p, busca))
        .map((p) => linha(p, em, papel))
        .filter(visao)
        .filter((l) => vinculos.length === 0 || (l.vinculo && vinculos.includes(l.vinculo.tipo)))
        .filter((l) => equipes.length === 0 || (l.equipe && equipes.includes(l.equipe.id)))
        .filter((l) => situacoes.length === 0 || (l.situacao && situacoes.includes(l.situacao)))
        .sort((x, y) => x.nome.localeCompare(y.nome, "pt-BR"));
      return json(200, linhas);
    },
    "POST /api/v1/pessoas/readmissao/busca": async (req) => {
      if (!podeEditar) return proibido();
      const { busca } = (await req.json()) as { busca: string };
      const digitos = busca.replace(/\D/g, "");
      const t = normalizar(busca);
      const porCpf = digitos.length === 11;
      if (!porCpf && t.length < 2) return json(200, []);
      const achados: Candidato[] = b.pessoas
        .filter((p) => (porCpf ? p.cpf === digitos : normalizar(`${p.nome} ${p.nome_social ?? ""} ${p.apelido ?? ""}`).includes(t)))
        .slice(0, 10)
        .map((p) => {
          const v = [...p.vinculos].sort((x, y) => y.numero - x.numero)[0];
          const ref = v ? dataRef(v, b.hoje) : b.hoje;
          const cargo = v && vigenteEm(v.cargo, ref);
          const escala = v && vigenteEm(v.escala, ref);
          return {
            id: p.id,
            nome: p.nome,
            apelido: p.apelido ?? null,
            situacao: principal(p, b.hoje)?.s ?? null,
            coincidencia: porCpf ? "cpf" : "nome",
            telefone: p.telefone ?? null,
            ultimo_vinculo: v
              ? {
                  id: v.id,
                  tipo: v.tipo,
                  inicio: v.inicio ?? null,
                  encerramento: v.encerramento ?? null,
                  encerramento_desconhecido: v.encerramento_desconhecido,
                  aberto: aberto(v),
                  cargo: cargo?.valor ?? null,
                }
              : null,
            sugestao: v
              ? {
                  tipo: v.tipo,
                  cargo_id: cargo && b.cargos.find((c) => c.id === cargo.valor.id)?.ativo ? cargo.valor.id : null,
                  tipo_escala: escala?.valor.tipo ?? null,
                  equipe_id: escala?.valor.equipe?.id ?? null,
                  turno: escala && !escala.valor.equipe ? (escala.valor.turno ?? null) : null,
                  especialidade: v.especialidade ?? null,
                }
              : null,
          };
        });
      return json(200, achados);
    },
    "GET /api/v1/pessoas/:id": (_req, { id }) => {
      const p = achar(id!);
      return p ? json(200, perfil(b, p, papel)) : naoEncontrado();
    },
    "PATCH /api/v1/pessoas/:id": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const p = achar(id!);
      if (!p) return naoEncontrado();
      const { campo, valor, versao } = (await req.json()) as {
        campo: string;
        valor: string | number | boolean | string[] | null;
        versao: number;
      };
      if (versao > p.versao || versao < 1) return invalido("versão inválida");
      if (campo === "nascimento_municipio_ibge") {
        const ident = (p.ficha ??= fichaVazia()).identificacao;
        const m = valor == null ? null : MUNICIPIOS_FICTICIOS.find((x) => x.codigo_ibge === valor);
        if (valor != null && !m) return json(422, { erro: "municipio_desconhecido", mensagem: "município desconhecido" });
        if (m && ident.nascimento_uf && m.uf !== ident.nascimento_uf)
          return json(422, { erro: "municipio_fora_da_uf", mensagem: `${m.nome} não fica em ${ident.nascimento_uf}` });
        ident.nascimento_municipio = m ? { ...m } : null;
        p.versao++;
        return json(200, { versao: p.versao });
      }
      if (campo === "nascimento_uf" && p.ficha && valor !== p.ficha.identificacao.nascimento_uf) p.ficha.identificacao.nascimento_municipio = null;
      const alvo = alvoFicha(p, campo);
      const registro = (alvo?.obj ?? p) as Record<string, unknown>;
      const ultima = p.ultimas[campo];
      // Alguém gravou depois da versão lida: conflito só se foi este mesmo campo.
      if (versao < p.versao && ultima && ultima.versao > versao) {
        return json(409, {
          erro: "conflito_campo",
          mensagem: `este campo foi alterado por ${ultima.por} enquanto você editava`,
          campo,
          valor_atual: texto(registro[campo]),
          alterado_por: ultima.por,
          alterado_em: ultima.em,
          versao: p.versao,
        });
      }
      // Texto vazio apaga; sim/não e listas vão como vieram (ValorCampo).
      const novo = typeof valor === "string" ? valor.trim() || null : (valor ?? null);
      if (campo === "nome" && !novo) return invalido("informe o nome");
      if (campo === "cpf" && novo != null && b.pessoas.some((o) => o.id !== p.id && o.cpf === novo))
        return conflito("cpf_em_uso", "já existe uma pessoa com este CPF; use a busca de readmissão");
      if (!alvo && novo != null && typeof novo !== "string") return invalido("este campo é texto");
      const antes = texto(registro[campo]);
      const guardado = alvo ? lerValorFicha(campo, novo) : novo;
      if (antes === texto(guardado)) return json(200, { versao: p.versao });
      registro[campo] = guardado;
      p.versao++;
      p.ultimas[campo] = {
        versao: p.versao,
        por: usuario,
        em: new Date().toISOString(),
      };
      extra(p, {
        acao: "mudanca",
        campo,
        antes: campo === "nascimento" && antes ? br(antes) : antes,
        depois: campo === "nascimento" && typeof novo === "string" ? br(novo) : texto(guardado),
        data: b.hoje,
        motivo: null,
      });
      return json(200, { versao: p.versao });
    },
    "POST /api/v1/pessoas/:id/revelar": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const p = achar(id!);
      if (!p) return naoEncontrado();
      const { campo } = (await req.json()) as { campo: "cpf" | "bancario" };
      return json(200, campo === "cpf" ? { cpf: p.cpf, bancario: null } : { cpf: null, bancario: p.bancario });
    },
    "POST /api/v1/vinculos/:id/:campo": async (req, { id, campo }) => {
      if (!podeEditar) return proibido();
      const achado = acharVinculo(id!);
      if (!achado) return naoEncontrado();
      const { p, v } = achado;
      if (campo === "desligar") {
        const erro = desligarVinculo(
          v,
          (await req.json()) as {
            data?: string;
            desconhecida?: boolean;
            motivo?: string;
          },
        );
        return erro ?? json(200, perfil(b, p, papel));
      }
      if (campo !== "cargo" && campo !== "escala" && campo !== "salario") return naoEncontrado();
      const m = (await req.json()) as Corpo<{
        valor: unknown;
        a_partir_de: string;
        tipo: "mudanca" | "correcao";
        motivo?: string | null;
        versao?: string | null;
      }>;
      const versaoAtual = `${campo[0]}${v.versoes[campo]}`;
      if (m.versao && m.versao !== versaoAtual) return conflito("vigencia_alterada", "o histórico mudou desde a leitura; recarregue");
      if (!aberto(v)) return conflito("vinculo_encerrado", "este vínculo já foi encerrado");
      if (v.inicio && m.a_partir_de < v.inicio) return antesDaAdmissao(v.inicio, m.a_partir_de);
      const motivo = m.motivo?.trim() || null;
      let antes: string | null;
      let depois: string | null;
      if (campo === "cargo") {
        const c = b.cargos.find((x) => x.id === m.valor);
        if (!c) return invalido("cargo inexistente");
        const atual = vigenteEm(v.cargo, m.a_partir_de);
        if (m.tipo === "mudanca" && atual?.valor.id === c.id) return invalido("o valor é o mesmo do vigente");
        antes = atual?.valor.nome ?? null;
        depois = c.nome;
        const valor = { id: c.id, nome: c.nome };
        if (m.tipo === "correcao" && atual) atual.valor = valor;
        else mudarLinha<LinhaCargoInterna>(v.cargo, m.a_partir_de, { valor, cargo_confianca: !!(m as { confianca?: boolean }).confianca });
      } else if (campo === "escala") {
        const valor = escalaDe(b, m.valor as ValorEscala);
        if (valor.tipo === "plantao_12x36" && !valor.equipe) return invalido("a escala 12x36 exige o plantão");
        const atual = vigenteEm(v.escala, m.a_partir_de);
        if (m.tipo === "mudanca" && atual && textoEscala(atual.valor) === textoEscala(valor)) return invalido("o valor é o mesmo do vigente");
        antes = atual ? textoEscala(atual.valor) : null;
        depois = textoEscala(valor);
        if (m.tipo === "correcao" && atual) atual.valor = valor;
        else mudarLinha<LinhaEscala>(v.escala, m.a_partir_de, { valor });
      } else {
        if (m.tipo === "correcao" && !motivo) return invalido("a correção de valor financeiro exige o motivo");
        const centavos = m.valor as number | null;
        const atual = vigenteEm(v.salario_excecao, m.a_partir_de);
        antes = atual ? reais(atual.valor_centavos) : null;
        depois = centavos === null ? null : reais(centavos);
        if (centavos === null) {
          if (!atual) return invalido("não há salário individual para encerrar");
          if (m.tipo === "correcao") v.salario_excecao.splice(v.salario_excecao.indexOf(atual), 1);
          else atual.fim = m.a_partir_de;
        } else if (m.tipo === "correcao" && atual) {
          atual.valor_centavos = centavos;
          atual.motivo = motivo;
        } else
          mudarLinha<LinhaSalario>(v.salario_excecao, m.a_partir_de, {
            valor_centavos: centavos,
            motivo,
          });
        extra(p, {
          acao: m.tipo === "correcao" ? "correcao" : m.a_partir_de > b.hoje ? "agendada" : "mudanca",
          campo: "salario_individual",
          antes,
          depois,
          data: m.a_partir_de,
          motivo,
        });
      }
      if (m.tipo === "correcao" && campo !== "salario")
        extra(p, {
          acao: "correcao",
          campo,
          antes,
          depois,
          data: m.a_partir_de,
          motivo,
        });
      v.versoes[campo]++;
      return json(200, perfil(b, p, papel));
    },
    "POST /api/v1/pessoas": async (req) => {
      if (!podeEditar) return proibido();
      const n = (await req.json()) as NovaPessoa;
      if (!n.nome?.trim()) return invalido("informe o nome");
      if (n.cpf && b.pessoas.some((p) => p.cpf === n.cpf))
        return conflito("cpf_em_uso", "já existe uma pessoa com este CPF; use a busca de readmissão");
      const id = `p-${++b.seq}`;
      const p: PessoaInterna = {
        id,
        versao: 1,
        nome: n.nome.trim(),
        nome_social: n.nome_social ?? null,
        apelido: n.apelido ?? null,
        nascimento: n.nascimento ?? null,
        cpf: n.cpf ?? null,
        rg: null,
        telefone: n.telefone ?? null,
        email: n.email ?? null,
        endereco: null,
        bancario: n.pix_chave
          ? {
              banco: null,
              agencia: null,
              conta: null,
              pix_chave: n.pix_chave,
              conta_situacao: null,
            }
          : null,
        observacao: null,
        vinculos: [],
        ultimas: {},
        extras: [],
        ficha: fichaVazia(),
      };
      const v = novoVinculo(p, n, 1);
      if ("status" in v) return v;
      p.vinculos.push(v);
      b.pessoas.push(p);
      return json(201, { id, vinculo_id: v.id });
    },
    "POST /api/v1/pessoas/:id/readmitir": async (req, { id }) => {
      if (!podeEditar) return proibido();
      const p = achar(id!);
      if (!p) return naoEncontrado();
      const n = (await req.json()) as Readmissao;
      if (n.encerrar_anterior) {
        const ant = p.vinculos.find((x) => x.id === n.encerrar_anterior!.vinculo_id);
        if (!ant) return naoEncontrado();
        const erro = desligarVinculo(ant, n.encerrar_anterior);
        if (erro) return erro;
      }
      const v = novoVinculo(p, n, Math.max(0, ...p.vinculos.map((x) => x.numero)) + 1);
      if ("status" in v) return v;
      p.vinculos.push(v);
      return json(201, { id: p.id, vinculo_id: v.id });
    },

    "GET /api/v1/matriculas/sugestao": () => json(200, { matricula: proximaMatricula(b) }),
    // Correção da admissão: as linhas que começavam na admissão antiga andam junto; a experiência também.
    "POST /api/v1/vinculos/:id/admissao": async (req, { id }) => {
      if (papel !== "direcao") return proibido();
      const achado = acharVinculo(id!);
      if (!achado) return naoEncontrado();
      const { p, v } = achado;
      const c = (await req.json()) as { inicio: string; motivo?: string | null; versao: number };
      if (!/^\d{4}-\d{2}-\d{2}$/.test(c.inicio ?? "")) return invalido("data inválida");
      if (v.tipo === "externo_extra") return invalido("vínculo externo não tem admissão");
      const versao = v.ficha?.versao_campos ?? 1;
      if (c.versao !== versao) return conflito("conflito_campo", "o vínculo foi alterado enquanto você editava");
      const velho = v.inicio ?? null;
      const series: Array<{ inicio?: string | null; fim?: string | null }[]> = [v.cargo, v.escala, v.salario_excecao, v.ficha?.departamento ?? []];
      for (const s of series) {
        const primeira = s.find((l) => l.inicio === velho);
        if (primeira?.fim && c.inicio >= primeira.fim)
          return conflito("linha_engolida", `A linha de ${formatarDataBr(primeira.inicio!)} ficaria inteira antes da nova data.`);
      }
      for (const s of series) for (const l of s) if (l.inicio === velho) l.inicio = c.inicio;
      const e = v.ficha?.experiencia;
      if (e && velho && e.inicio === velho) {
        const delta = Math.round((Date.parse(c.inicio) - Date.parse(velho)) / 864e5);
        e.inicio = c.inicio;
        e.termino = somarDias(e.termino, delta);
      }
      v.inicio = c.inicio;
      if (v.ficha) v.ficha.versao_campos++;
      extra(p, { acao: "correcao", campo: "admissao", antes: velho, depois: c.inicio, data: b.hoje, motivo: c.motivo?.trim() || null });
      return json(200, perfil(b, p, papel));
    },
    "PATCH /api/v1/vinculos/:id/matricula": async (req, { id }) => {
      if (papel !== "direcao") return proibido();
      const p = b.pessoas.find((x) => x.vinculos.some((v) => v.id === id));
      const v = p?.vinculos.find((x) => x.id === id);
      if (!p || !v) return naoEncontrado();
      const c = (await req.json()) as { matricula: number; motivo: string; versao: number };
      if (!c.motivo?.trim()) return invalido("a correção da matrícula exige o motivo");
      const versao = v.ficha?.versao_campos ?? 1;
      if (c.versao !== versao) return conflito("conflito_campo", "o vínculo foi alterado enquanto você editava");
      if (b.pessoas.some((x) => x.vinculos.some((y) => y.matricula === c.matricula))) return conflito("matricula_em_uso", "esta matrícula é de outro vínculo");
      // Como o servidor (12106b8): a correção libera o número anterior, que nunca valeu.
      const antes = v.matricula;
      v.matricula = c.matricula;
      b.matriculasUsadas = [...b.matriculasUsadas.filter((n) => n !== antes), c.matricula];
      if (v.ficha) v.ficha.versao_campos++;
      extra(p, { acao: "correcao", campo: "matricula", antes: antes == null ? null : `#${antes}`, depois: `#${c.matricula}`, data: b.hoje, motivo: c.motivo.trim() });
      // Como o servidor: devolve o perfil inteiro.
      return json(200, perfil(b, p, papel));
    },

    // Cadastros (Direção).
    // Como o servidor: pela ordem da casa (sem ordem por último), depois pelo nome.
    "GET /api/v1/cargos": () =>
      json(
        200,
        [...b.cargos]
          .sort((x, y) => (x.padroes.ordem ?? 1e9) - (y.padroes.ordem ?? 1e9) || x.nome.localeCompare(y.nome, "pt-BR"))
          .map(cargoVista),
      ),
    "POST /api/v1/cargos": async (req) => {
      if (papel !== "direcao") return proibido();
      const n = (await req.json()) as {
        nome: string;
        cbo?: string | null;
        salario_centavos?: number | null;
        a_partir_de?: string | null;
        padroes?: CargoInterno["padroes"];
      };
      const nome = n.nome?.trim() ?? "";
      if (!nome || nome.length > 80) return invalido("o nome do cargo precisa ter de 1 a 80 caracteres");
      if (b.cargos.some((c) => normalizar(c.nome) === normalizar(nome))) return conflito("cargo_existente", "já existe um cargo com este nome");
      if (n.salario_centavos != null && !n.a_partir_de) return invalido("informe a partir de quando vale o salário");
      if (codigoEmUso(n.padroes?.codigo, null)) return conflito("codigo_existente", "já existe um cargo com este código");
      const c: CargoInterno = {
        id: `c-${++b.seq}`,
        nome,
        cbo: n.cbo ?? null,
        padroes: n.padroes ?? {},
        ativo: true,
        salarios:
          n.salario_centavos != null
            ? [
                {
                  id: `cs-${b.seq}`,
                  inicio: n.a_partir_de!,
                  fim: null,
                  valor_centavos: n.salario_centavos,
                },
              ]
            : [],
        versao: 1,
      };
      b.cargos.push(c);
      return json(201, cargoVista(c));
    },
    "PATCH /api/v1/cargos/:id": async (req, { id }) => {
      if (papel !== "direcao") return proibido();
      const c = b.cargos.find((x) => x.id === id);
      if (!c) return naoEncontrado();
      const a = (await req.json()) as {
        nome?: string | null;
        cbo?: string | null;
        ativo?: boolean | null;
        padroes?: CargoInterno["padroes"] | null;
      };
      if (a.padroes && codigoEmUso(a.padroes.codigo, c.id)) return conflito("codigo_existente", "já existe um cargo com este código");
      if (a.padroes) c.padroes = a.padroes; // presente = substitui todos os padrões
      if (a.cbo != null) c.cbo = a.cbo.trim() || null;
      if (a.nome != null) {
        const nome = a.nome.trim();
        if (!nome) return invalido("o nome do cargo precisa ter de 1 a 80 caracteres");
        if (b.cargos.some((x) => x.id !== c.id && normalizar(x.nome) === normalizar(nome)))
          return conflito("cargo_existente", "já existe um cargo com este nome");
        c.nome = nome;
        for (const p of b.pessoas) for (const v of p.vinculos) for (const l of v.cargo) if (l.valor.id === c.id) l.valor = { id: c.id, nome };
      }
      if (a.ativo != null) c.ativo = a.ativo;
      return json(200, cargoVista(c));
    },
    "POST /api/v1/cargos/:id/salario": async (req, { id }) => {
      if (papel !== "direcao") return proibido();
      const c = b.cargos.find((x) => x.id === id);
      if (!c) return naoEncontrado();
      const m = (await req.json()) as {
        valor?: number | null;
        a_partir_de: string;
        tipo: "mudanca" | "correcao";
        motivo?: string | null;
        versao?: string | null;
      };
      if (m.versao && m.versao !== `cs${c.versao}`) return conflito("vigencia_alterada", "o histórico mudou desde a leitura; recarregue");
      if (m.tipo === "correcao" && !m.motivo?.trim()) return invalido("a correção de valor financeiro exige o motivo");
      if (m.valor != null && m.valor < 0) return invalido("o salário não pode ser negativo");
      const atual = vigenteEm(c.salarios, m.a_partir_de);
      if (m.valor == null) {
        if (atual) atual.fim = m.a_partir_de;
      } else if (m.tipo === "correcao" && atual) atual.valor_centavos = m.valor;
      else if (m.tipo === "mudanca" && atual?.valor_centavos === m.valor) return invalido("o valor é o mesmo do vigente");
      else mudarLinha(c.salarios, m.a_partir_de, { valor_centavos: m.valor });
      c.versao++;
      return json(200, cargoVista(c));
    },
    "GET /api/v1/equipes": () => json(200, [...b.equipes].sort((x, y) => x.codigo.localeCompare(y.codigo)).map(equipeVista)),
    "POST /api/v1/equipes": async (req) => {
      if (papel !== "direcao") return proibido();
      const n = (await req.json()) as {
        codigo: string;
        nome?: string | null;
        turno: "D" | "N";
        hora_inicio: string;
        hora_fim: string;
        ancora: string;
        vigente_desde?: string | null;
      };
      const codigo = n.codigo?.trim().toUpperCase() ?? "";
      if (!/^[A-Z0-9-]{1,16}$/.test(codigo)) return invalido("o código do plantão precisa ter de 1 a 16 letras, números ou hífen");
      if (b.equipes.some((e) => e.codigo === codigo)) return conflito("equipe_existente", "já existe um plantão com este código");
      if (![n.hora_inicio, n.hora_fim].every((h) => /^([01]\d|2[0-3]):[0-5]\d$/.test(h ?? ""))) return invalido("hora inválida (use HH:MM)");
      const e: EquipeInterna = {
        id: `e-${++b.seq}`,
        codigo,
        nome: n.nome?.trim() || null,
        turno: n.turno,
        hora_inicio: n.hora_inicio,
        hora_fim: n.hora_fim,
        ciclo: "12x36",
        ativa: true,
        ancoras: [
          {
            id: `ea-${b.seq}`,
            inicio: n.vigente_desde ?? n.ancora,
            fim: null,
            data_ancora: n.ancora,
          },
        ],
        versao: 1,
        lideres: [],
        versaoLideres: 1,
      };
      b.equipes.push(e);
      return json(201, equipeVista(e));
    },
    "PATCH /api/v1/equipes/:id": async (req, { id }) => {
      if (papel !== "direcao") return proibido();
      const e = b.equipes.find((x) => x.id === id);
      if (!e) return naoEncontrado();
      const a = (await req.json()) as {
        codigo?: string | null;
        nome?: string | null;
        hora_inicio?: string | null;
        hora_fim?: string | null;
        ativa?: boolean | null;
        turno?: "D" | "N" | null;
      };
      // Como o servidor: noturno atravessa a meia-noite (início ≥ fim); diurno não.
      const turno = a.turno ?? e.turno;
      const ini = a.hora_inicio ?? e.hora_inicio;
      const fim = a.hora_fim ?? e.hora_fim;
      if ((turno === "N") !== ini >= fim) return invalido(`turno ${turno === "N" ? "noturno" : "diurno"} incoerente com ${ini}–${fim}`);
      if (a.turno != null) e.turno = a.turno;
      if (a.codigo != null) {
        const codigo = a.codigo.trim().toUpperCase();
        if (!/^[A-Z0-9-]{1,16}$/.test(codigo)) return invalido("o código do plantão precisa ter de 1 a 16 letras, números ou hífen");
        if (b.equipes.some((x) => x.id !== e.id && x.codigo === codigo)) return conflito("equipe_existente", "já existe um plantão com este código");
        e.codigo = codigo;
      }
      if (a.nome !== undefined) e.nome = a.nome?.trim() || null;
      for (const h of [a.hora_inicio, a.hora_fim])
        if (h != null && !/^([01]\d|2[0-3]):[0-5]\d$/.test(h)) return invalido("hora inválida (use HH:MM)");
      if (a.hora_inicio != null) e.hora_inicio = a.hora_inicio;
      if (a.hora_fim != null) e.hora_fim = a.hora_fim;
      if (a.ativa != null) e.ativa = a.ativa;
      return json(200, equipeVista(e));
    },
    "POST /api/v1/equipes/:id/ancora": async (req, { id }) => {
      if (papel !== "direcao") return proibido();
      const e = b.equipes.find((x) => x.id === id);
      if (!e) return naoEncontrado();
      const m = (await req.json()) as {
        valor: string;
        a_partir_de: string;
        tipo: "mudanca" | "correcao";
        motivo?: string | null;
        versao?: string | null;
      };
      if (m.versao && m.versao !== `ea${e.versao}`) return conflito("vigencia_alterada", "o histórico mudou desde a leitura; recarregue");
      const atual = vigenteEm(e.ancoras, m.a_partir_de);
      if (m.tipo === "correcao" && atual) atual.data_ancora = m.valor;
      else if (atual?.data_ancora === m.valor) return invalido("o valor é o mesmo do vigente");
      else mudarLinha(e.ancoras, m.a_partir_de, { data_ancora: m.valor });
      e.versao++;
      return json(200, equipeVista(e));
    },
    "POST /api/v1/equipes/:id/lider": async (req, { id }) => {
      if (papel !== "direcao") return proibido();
      const e = b.equipes.find((x) => x.id === id);
      if (!e) return naoEncontrado();
      const m = (await req.json()) as { pessoa_id: string | null; a_partir_de: string; tipo: "mudanca" | "correcao"; motivo?: string | null; versao?: string | null };
      if (m.versao && m.versao !== `el${e.versaoLideres}`) return conflito("vigencia_alterada", "o histórico mudou desde a leitura; recarregue");
      const pessoa = m.pessoa_id ? achar(m.pessoa_id) : null;
      if (m.pessoa_id && !pessoa) return invalido("pessoa não encontrada");
      if (m.tipo === "correcao" && !m.motivo?.trim()) return invalido("informe o motivo da correção");
      const atual = vigenteEm(e.lideres, m.a_partir_de);
      if (m.tipo === "correcao") {
        if (!atual) return invalido("não há líder nesta data para corrigir");
        if (pessoa) Object.assign(atual, { pessoa_id: pessoa.id, nome: pessoa.nome });
        else e.lideres = e.lideres.filter((l) => l !== atual);
      } else {
        if ((atual?.pessoa_id ?? null) === (m.pessoa_id ?? null)) return invalido("o valor é o mesmo do vigente");
        // Mudança: fecha a linha aberta na data; "sem líder" é um buraco, não uma linha.
        const fimAntigo = atual?.fim ?? null;
        if (atual) atual.fim = m.a_partir_de;
        if (pessoa) e.lideres.push({ id: `el-${++b.seq}`, inicio: m.a_partir_de, fim: fimAntigo, pessoa_id: pessoa.id, nome: pessoa.nome });
        e.lideres.sort((x, y) => x.inicio.localeCompare(y.inicio));
      }
      e.versaoLideres++;
      return json(200, equipeVista(e));
    },
  };
  // A ficha (fatia 1b) acrescenta rotas; o "revelar" atende os dois conjuntos de campos.
  return {
    ...base,
    ...ficha,
    ...rotasEscala(b, papel),
    ...rotasPagamentos(b, (b.pagamentos ??= criarBancoPagamentos(b)), papel),
    ...rotasApuracao(b, (b.apuracao ??= criarBancoApuracao(b)), papel),
    ...rotasFechamento(b, (b.fechamento ??= criarBancoFechamento()), papel),
    ...rotasLote(b, { ...base, ...ficha }, papel),
    ...rotasMescla(b, base, papel),
    "POST /api/v1/pessoas/:id/revelar": async (req, params) => {
      const { campo } = (await req.clone().json()) as { campo: string };
      return (campo === "cpf" || campo === "bancario" ? base : ficha)["POST /api/v1/pessoas/:id/revelar"]!(req, params);
    },
  };
}

// ── Lote (fatia 4b): imita `POST /lotes/previa`, `/lotes` e `/lotes/{id}/desfazer` para cargo e equipe (alvos são
// vínculos), e para a elegibilidade de benefícios (F3). Grava pela mesma rota de vigência da ficha; os outros campos
// respondem 422.
type ElegibilidadeFalsa = { va: boolean; vt: boolean; vt_passagens_dia?: number | null; adiantamento: boolean };
type AlteracaoLoteFalsa = {
  campo: string;
  cargo_id?: string | null;
  valor?: ValorEscala | ElegibilidadeFalsa | null;
  vigencia?: { a_partir_de: string; tipo: "mudanca" | "correcao"; motivo?: string | null };
};

function rotasLote(b: Banco, base: Record<string, Manipulador>, papel: Papel): Record<string, Manipulador> {
  const lotes = new Map<string, { antes: PessoaInterna[]; depois: string[] }>();
  const idempotentes = new Map<string, Resposta>();
  const acharV = (id: string) => {
    for (const p of b.pessoas) {
      const v = p.vinculos.find((x) => x.id === id);
      if (v) return { p, v };
    }
    return undefined;
  };
  const versao = (a: AlteracaoLoteFalsa, v: VinculoInterno) =>
    a.campo === "cargo" ? v.versoes.cargo : a.campo === "elegibilidade" ? (v.ficha?.versao_elegibilidade ?? 1) : v.versoes.escala;
  const resumoEleg = (e: ElegibilidadeFalsa | null | undefined) =>
    !e ? "Nenhum" : [e.va && "VA", e.vt && `VT (${e.vt_passagens_dia ?? 2} por dia)`, e.adiantamento && "Adiantamento"].filter(Boolean).join(" · ") || "Nenhum";
  function itemEleg(a: AlteracaoLoteFalsa, id: string, p: PessoaInterna, v: VinculoInterno) {
    const d = a.vigencia!.a_partir_de;
    const serie = v.ficha?.elegibilidade ?? [];
    const erro = !aberto(v) ? "este vínculo já foi encerrado" : v.inicio && d < v.inicio ? "a data é antes do início do vínculo" : null;
    const atual = resumoEleg(vigenteEm(serie, d)?.valor);
    const novo = resumoEleg(a.valor as ElegibilidadeFalsa);
    const avisos = serie.some((x) => (x.inicio ?? "") > d) ? ["agendada_depois"] : [];
    return { id, pessoa_id: p.id, nome: p.nome, matricula: v.matricula ?? null, atual: erro ? null : atual, novo: erro ? null : novo, muda: !erro && atual !== novo, avisos, erro, versao: versao(a, v) };
  }
  const rotuloEscala = (e: ValorEscala | null | undefined) =>
    e?.equipe_id ? (b.equipes.find((x) => x.id === e.equipe_id)?.codigo ?? "?") : e?.tipo === "jornada_programada" ? "Jornada programada" : "Sem equipe";
  function item(a: AlteracaoLoteFalsa, id: string) {
    const achado = acharV(id);
    if (!achado) return { id, pessoa_id: null, nome: null, matricula: null, atual: null, novo: null, muda: false, avisos: [], erro: "vínculo não encontrado", versao: 0 };
    const { p, v } = achado;
    if (a.campo === "elegibilidade") return itemEleg(a, id, p, v);
    const valor = a.valor as ValorEscala | null | undefined;
    const d = a.vigencia!.a_partir_de;
    const l = linha(p, d, papel);
    const atualId = a.campo === "cargo" ? (l.cargo?.id ?? null) : l.equipe ? `e:${l.equipe.id}` : `t:${vigenteEm(v.escala, d)?.valor.tipo ?? ""}`;
    const novoId = a.campo === "cargo" ? a.cargo_id : valor?.equipe_id ? `e:${valor.equipe_id}` : `t:${valor?.tipo ?? ""}`;
    const avisos: string[] = [];
    if (l.situacao !== "ativo" && l.situacao !== "afastado") avisos.push("desligado");
    const serie = a.campo === "cargo" ? v.cargo : v.escala;
    if (serie.some((x) => (x.inicio ?? "") > d)) avisos.push("agendada_depois");
    const erro = !aberto(v) ? "este vínculo já foi encerrado" : v.inicio && d < v.inicio ? "a data é antes do início do vínculo" : null;
    const atual = erro ? null : a.campo === "cargo" ? (l.cargo?.nome ?? null) : (l.equipe?.codigo ?? "Sem equipe");
    const novo = erro ? null : a.campo === "cargo" ? (b.cargos.find((c) => c.id === a.cargo_id)?.nome ?? null) : rotuloEscala(valor);
    return { id, pessoa_id: p.id, nome: p.nome, matricula: v.matricula ?? null, atual, novo, muda: !erro && atualId !== novoId, avisos, erro, versao: versao(a, v) };
  }
  const recusar = (a: AlteracaoLoteFalsa) =>
    papel === "consulta"
      ? json(403, { erro: "proibido", mensagem: "sem permissão" })
      : a.campo !== "cargo" && a.campo !== "escala" && a.campo !== "elegibilidade"
        ? invalido("campo ainda não simulado")
        : !a.vigencia
          ? invalido("cargo e plantão pedem a vigência")
          : null;
  return {
    "POST /api/v1/lotes/previa": async (req) => {
      const m = (await req.json()) as { alteracao: AlteracaoLoteFalsa; alvos: string[] };
      const r = recusar(m.alteracao);
      if (r) return r;
      const itens = m.alvos.map((id) => item(m.alteracao, id));
      return json(200, { itens, mudam: itens.filter((i) => i.muda).length });
    },
    "POST /api/v1/lotes": async (req) => {
      const chave = req.headers.get("Idempotency-Key") ?? "";
      if (idempotentes.has(chave)) return idempotentes.get(chave)!;
      const m = (await req.json()) as { alteracao: AlteracaoLoteFalsa; itens: Array<{ id: string; versao: number }> };
      const a = m.alteracao;
      const r = recusar(a);
      if (r) return r;
      const afetadas = m.itens.flatMap((x) => {
        const achado = acharV(x.id);
        return achado ? [achado.p] : [];
      });
      const antes = afetadas.map((p) => structuredClone(p));
      const itens = [];
      let gravados = 0;
      for (const x of m.itens) {
        const it = item(a, x.id);
        const achado = acharV(x.id);
        const base_ = { id: x.id, nome: it.nome, atual: it.atual, novo: it.novo };
        if (!achado || it.erro) {
          itens.push({ ...base_, situacao: "invalido", status: 422, codigo: "invalido", mensagem: it.erro });
          continue;
        }
        if (versao(a, achado.v) !== x.versao) {
          itens.push({ ...base_, situacao: "conflito", status: 409, codigo: "vigencia_alterada", mensagem: "mudou desde a prévia" });
          continue;
        }
        if (!it.muda) {
          itens.push({ ...base_, situacao: "sem_mudanca", status: 200, codigo: null, mensagem: null });
          continue;
        }
        const corpo = { ...a.vigencia, valor: a.campo === "cargo" ? a.cargo_id : a.valor };
        const pedido = new Request("http://falso/", { method: "POST", body: JSON.stringify(corpo) });
        const rr =
          a.campo === "elegibilidade"
            ? await base["POST /api/v1/vinculos/:id/elegibilidade"]!(pedido, { id: x.id })
            : await base["POST /api/v1/vinculos/:id/:campo"]!(pedido, { id: x.id, campo: a.campo });
        const erro = rr.corpo as { erro?: string; mensagem?: string } | undefined;
        if (rr.status === 200) gravados++;
        itens.push(
          rr.status === 200
            ? { ...base_, situacao: "gravado", status: 200, codigo: null, mensagem: null }
            : { ...base_, situacao: "invalido", status: rr.status, codigo: erro?.erro ?? "invalido", mensagem: erro?.mensagem ?? "recusado" },
        );
      }
      const loteId = gravados ? `lote-${++b.seq}` : null;
      if (loteId) lotes.set(loteId, { antes, depois: afetadas.map((p) => JSON.stringify(p)) });
      const resposta = json(200, { lote_id: loteId, gravados, itens });
      idempotentes.set(chave, resposta);
      return resposta;
    },
    // Exportação (fatia 4b): confere só a regra das colunas sensíveis; o arquivo é um texto qualquer.
    "GET /api/v1/pessoas/exportar": (req) => {
      const q = new URL(req.url).searchParams;
      const sensiveis = q.getAll("coluna").filter((c) => !["matricula", "nome", "apelido", "situacao", "vinculo", "inicio", "cargo", "departamento", "equipe", "telefone"].includes(c));
      if (sensiveis.length && q.get("sensiveis") !== "true")
        return json(422, { erro: "coluna_sensivel_nao_marcada", mensagem: `marque as colunas sensíveis para exportar: ${sensiveis.join(", ")}` });
      if (sensiveis.length && papel === "consulta") return json(403, { erro: "proibido", mensagem: "sem permissão para dados pessoais" });
      return json(200, "nome;telefone");
    },
    "POST /api/v1/lotes/:id/desfazer": (_req, { id }) => {
      const lote = lotes.get(id!);
      if (!lote) return json(404, { erro: "nao_encontrado", mensagem: "lote não encontrado" });
      const editados = lote.antes.filter((a, i) => JSON.stringify(b.pessoas.find((p) => p.id === a.id)) !== lote.depois[i]);
      if (editados.length)
        return conflito(
          "lote_editado_depois",
          `não dá para desfazer: ${editados.map((p) => p.nome).join(", ")} foi alterado depois do lote (ou o lote já foi desfeito)`,
        );
      for (const a of lote.antes) b.pessoas[b.pessoas.findIndex((p) => p.id === a.id)] = a;
      lotes.delete(id!);
      return json(200, { lote_id: `lote-${++b.seq}`, revertidos: lote.antes.length });
    },
  };
}

/** Resolve "MÉTODO /caminho" contra as chaves com `:param`. */
export function casarRota(rotas: Record<string, Manipulador>, metodo: string, caminho: string) {
  const exata = rotas[`${metodo} ${caminho}`];
  if (exata) return { manipulador: exata, params: {} };
  const partes = caminho.split("/");
  // Entre os padrões que casam, o mais específico (menos segmentos variáveis): "/vinculos/:id/ocorrencias" ganha de "/vinculos/:id/:campo".
  let melhor: { manipulador: Manipulador; params: Record<string, string>; variaveis: number } | undefined;
  for (const [chave, manipulador] of Object.entries(rotas)) {
    const [m, padrao] = chave.split(" ") as [string, string];
    if (m !== metodo) continue;
    const ps = padrao.split("/");
    if (ps.length !== partes.length) continue;
    const params: Record<string, string> = {};
    if (ps.every((s, i) => (s.startsWith(":") ? ((params[s.slice(1)] = decodeURIComponent(partes[i]!)), true) : s === partes[i]))) {
      const variaveis = ps.filter((s) => s.startsWith(":")).length;
      if (!melhor || variaveis < melhor.variaveis) melhor = { manipulador, params, variaveis };
    }
  }
  return melhor && { manipulador: melhor.manipulador, params: melhor.params };
}

/**
 * Mesclar (contrato da fatia 4b, só a Direção): campos simples lado a lado, vínculos movidos para a sobrevivente, a
 * duplicada sai da lista e o perfil dela responde com o da sobrevivente (o fetch real segue o 308 sozinho).
 */
function rotasMescla(b: Banco, base: Record<string, Manipulador>, papel: Papel): Record<string, Manipulador> {
  const lapides = new Map<string, string>();
  const idempotentes = new Map<string, Resposta>();
  const CAMPOS = [
    ["nome", "geral"],
    ["apelido", "geral"],
    ["telefone", "geral"],
    ["email", "pessoal"],
    ["nascimento", "pessoal"],
    ["endereco", "pessoal"],
  ] as const;
  const valor = (p: PessoaInterna, c: string) => ((p as unknown as Record<string, string | null | undefined>)[c] ?? null) || null;
  const achar = (id: string) => b.pessoas.find((p) => p.id === id);
  function previa(sId: string, dId: string) {
    const s = achar(sId);
    const d = achar(dId);
    if (!s || !d) return null;
    const resumo = (p: PessoaInterna) => ({ id: p.id, nome: p.nome, versao: p.versao, matriculas: p.vinculos.flatMap((v) => (v.matricula != null ? [v.matricula] : [])) });
    const campos = CAMPOS.flatMap(([campo, classe]) => {
      const vs = valor(s, campo);
      const vd = valor(d, campo);
      if (vs == null && vd == null) return [];
      return [{ campo, classe, sobrevivente: vs, duplicada: vd, iguais: vs === vd, padrao: vs == null ? "duplicada" : "sobrevivente" }];
    });
    const abertos = (p: PessoaInterna) => p.vinculos.some((v) => v.encerramento == null && !v.encerramento_desconhecido);
    return {
      sobrevivente: resumo(s),
      duplicada: resumo(d),
      campos,
      mover: { vinculos: d.vinculos.length, documentos: 0, contatos: 0, dependentes: 0, ocorrencias: 0, liderancas: 0 },
      bloqueio: abertos(s) && abertos(d) ? "os vínculos das duas se sobrepõem no tempo; encerre um deles antes de mesclar" : null,
    };
  }
  return {
    "GET /api/v1/pessoas/:id": (req, params) => base["GET /api/v1/pessoas/:id"]!(req, { ...params, id: lapides.get(params.id!) ?? params.id! }),
    "POST /api/v1/pessoas/mesclar/previa": async (req) => {
      if (papel !== "direcao") return json(403, { erro: "proibido", mensagem: "só a Direção mescla cadastros" });
      const { sobrevivente_id, duplicada_id } = (await req.json()) as { sobrevivente_id: string; duplicada_id: string };
      const r = previa(sobrevivente_id, duplicada_id);
      return r ? json(200, r) : json(404, { erro: "nao_encontrado", mensagem: "pessoa inexistente ou já mesclada" });
    },
    "POST /api/v1/pessoas/mesclar": async (req) => {
      if (papel !== "direcao") return json(403, { erro: "proibido", mensagem: "só a Direção mescla cadastros" });
      const chave = req.headers.get("Idempotency-Key") ?? "";
      const repetida = idempotentes.get(chave);
      if (repetida) return repetida;
      const c = (await req.json()) as {
        sobrevivente_id: string;
        duplicada_id: string;
        escolhas?: Array<{ campo: string; lado: "sobrevivente" | "duplicada" }>;
        motivo: string;
        versao_sobrevivente: number;
        versao_duplicada: number;
      };
      const r = previa(c.sobrevivente_id, c.duplicada_id);
      if (!r) return json(404, { erro: "nao_encontrado", mensagem: "pessoa inexistente ou já mesclada" });
      if (r.bloqueio) return json(422, { erro: "vinculos_sobrepostos", mensagem: r.bloqueio });
      if (r.sobrevivente.versao !== c.versao_sobrevivente || r.duplicada.versao !== c.versao_duplicada)
        return json(409, { erro: "pessoa_alterada", mensagem: "uma das pessoas foi alterada depois da prévia; confira de novo" });
      const s = achar(c.sobrevivente_id)!;
      const d = achar(c.duplicada_id)!;
      const lado = new Map<string, string>(r.campos.map((x) => [x.campo, x.padrao]));
      for (const e of c.escolhas ?? []) lado.set(e.campo, e.lado);
      for (const [campo, l] of lado) if (l === "duplicada") (s as unknown as Record<string, unknown>)[campo] = valor(d, campo);
      s.vinculos.push(...d.vinculos);
      s.versao += 1;
      b.pessoas = b.pessoas.filter((p) => p.id !== d.id);
      lapides.set(d.id, s.id);
      const resp = json(200, { sobrevivente_id: s.id, movidos: r.mover });
      idempotentes.set(chave, resp);
      return resp;
    },
  };
}
