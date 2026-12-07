// Pessoas FICTÍCIAS e um servidor falso das rotas de pessoas (F1, fatia 1), para os testes e as prévias.
// Nomes claramente inventados; CPF e telefone são gerados na execução (nada com formato de CPF/telefone no código).
// Só importa tipos: roda também direto no Node (prévias com Playwright), sem o alias `@/`.
import type {
  Agendada,
  Candidato,
  Cargo,
  Equipe,
  Escala,
  EventoHistorico,
  PessoaLinha,
  PessoaPerfil,
  Situacao,
  TipoEscala,
  TipoVinculo,
  Vigencia,
  Vinculo,
} from "../api/pessoas";

export type Resposta = { status: number; corpo?: unknown };
export type Manipulador = (req: Request, p: Record<string, string>) => Resposta | Promise<Resposta>;

type PessoaInterna = Omit<PessoaPerfil, "cpf_mascarado" | "situacao"> & {
  cpf: string | null;
  alterado_por: string;
  alterado_em: string;
  /** Eventos que não saem das vigências: correções e alterações de campos simples. */
  extras?: EventoHistorico[];
};
export type Banco = { hoje: string; pessoas: PessoaInterna[]; cargos: Cargo[]; equipes: Equipe[]; seq: number };

const NOMES = [
  "Alice Fictícia", "Bruno Exemplo", "Carla Modelo", "Davi Amostra", "Elisa Simulada", "Fábio Imaginário",
  "Gabriela Sintética", "Hugo Fictício", "Isabel Exemplo", "Joaquim Modelo", "Karina Amostra", "Lauro Simulado",
  "Marina Imaginária", "Nelson Sintético", "Olívia Fictícia", "Paulo Exemplo", "Quitéria Modelo", "Rafael Amostra",
  "Sônia Simulada", "Tiago Imaginário", "Úrsula Sintética", "Vera Fictícia", "Wagner Exemplo", "Yara Modelo",
  "Zélia Amostra", "Bianca Simulada", "Caio Imaginário", "Denise Sintética", "Edson Fictício", "Flávia Exemplo",
];
const APELIDOS: Record<number, string> = { 3: "Davizinho", 11: "Lau", 16: "Quita", 22: "Waguinho" };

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

export function mascararCpf(cpf: string | null): string | null {
  return cpf ? `•••.•••.•${cpf.slice(7, 9)}-${cpf.slice(9)}` : null;
}

export function formatarCpfCompleto(cpf: string): string {
  return [cpf.slice(0, 3), ".", cpf.slice(3, 6), ".", cpf.slice(6, 9), "-", cpf.slice(9)].join("");
}

function data(a: number, m: number, d: number) {
  return `${a}-${String(m).padStart(2, "0")}-${String(d).padStart(2, "0")}`;
}

const CARGOS: Cargo[] = [
  { id: "c-cuidador", nome: "Cuidador(a) de idosos", salario_centavos: 210_000 },
  { id: "c-tecnico", nome: "Técnico(a) de enfermagem", salario_centavos: 290_000 },
  { id: "c-enfermeiro", nome: "Enfermeiro(a)", salario_centavos: 480_000 },
  { id: "c-cozinha", nome: "Cozinheiro(a)", salario_centavos: 200_000 },
  { id: "c-limpeza", nome: "Auxiliar de limpeza", salario_centavos: 180_000 },
  { id: "c-lavanderia", nome: "Auxiliar de lavanderia", salario_centavos: 180_000 },
  { id: "c-fisio", nome: "Fisioterapeuta", salario_centavos: null },
  { id: "c-plantonista", nome: "Plantonista extra", salario_centavos: null },
];

const EQUIPES: Equipe[] = [
  { id: "e-pl1d", codigo: "PL1D", turno: "D", inicio: "07:00", fim: "19:00", ancora: "2025-01-01" },
  { id: "e-pl2d", codigo: "PL2D", turno: "D", inicio: "07:00", fim: "19:00", ancora: "2025-01-02" },
  { id: "e-pl1n", codigo: "PL1N", turno: "N", inicio: "19:00", fim: "07:00", ancora: "2025-01-01" },
  { id: "e-pl2n", codigo: "PL2N", turno: "N", inicio: "19:00", fim: "07:00", ancora: "2025-01-02" },
];

function refCargo(id: string) {
  const c = CARGOS.find((x) => x.id === id)!;
  return { id: c.id, nome: c.nome };
}
function refEquipe(id: string | null) {
  const e = EQUIPES.find((x) => x.id === id);
  return e ? { id: e.id, codigo: e.codigo, turno: e.turno } : null;
}

/** Um banco novo, com ~30 pessoas e histórico variado: mudanças, correção, agendada, desligados, readmitida, externos. */
export function criarBanco(hoje = "2026-12-07"): Banco {
  const r = aleatorio(20261207);
  const pessoas: PessoaInterna[] = NOMES.map((nome, i) => {
    const id = `p-${String(i + 1).padStart(2, "0")}`;
    const externo = i >= 26;
    const tipo: TipoVinculo = externo ? "externo_extra" : i % 9 === 4 ? "informal" : i === 7 ? "contrato" : "clt";
    const cargoId = externo
      ? "c-plantonista"
      : tipo === "contrato"
        ? "c-fisio"
        : (["c-cuidador", "c-cuidador", "c-cuidador", "c-tecnico", "c-cozinha", "c-limpeza", "c-lavanderia", "c-enfermeiro"] as const)[i % 8]!;
    const equipeId = ["c-cuidador", "c-tecnico"].includes(cargoId) ? EQUIPES[i % 4]!.id : null;
    const inicio = externo ? null : data(2019 + (i % 7), 1 + ((i * 5) % 12), 1 + ((i * 7) % 27));
    const v: Vinculo = {
      id: `v-${id}-1`,
      tipo,
      numero: 1,
      inicio,
      encerramento: null,
      encerramento_desconhecido: false,
      motivo_encerramento: null,
      matricula: externo ? null : String(1000 + i),
      cargo: [{ id: `vc-${id}-1`, inicio: inicio ?? "2026-01-01", fim: null, valor: refCargo(cargoId) }],
      escala: [
        {
          id: `ve-${id}-1`,
          inicio: inicio ?? "2026-01-01",
          fim: null,
          valor: { tipo: (equipeId ? "plantao_12x36" : "expediente_5x2") as TipoEscala, equipe: refEquipe(equipeId) },
        },
      ],
      salario_excecao: [],
      salario_efetivo: null,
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
      banco: externo ? null : { banco: "Banco Exemplo", agencia: String(1000 + i * 3), conta: `${20000 + i * 17}-${i % 10}`, pix: null },
      observacao: null,
      vinculos: [v],
      historico: [],
      alterado_por: "Ana Sintética",
      alterado_em: "2026-12-01T12:00:00.000Z",
    };
    return p;
  });

  const p = (n: number) => pessoas[n - 1]!;
  const v1 = (n: number) => p(n).vinculos[0]!;

  // Promoção: cuidadora que virou técnica em 01/06/2026.
  mudarValor(v1(1).cargo, "2026-06-01", refCargo("c-tecnico"));
  // Troca de equipe em 01/09/2026.
  mudarValor(v1(2).escala, "2026-09-01", { tipo: "plantao_12x36", equipe: refEquipe("e-pl2n") });
  // Mudança agendada (futura): cargo a partir de 01/01/2027.
  mudarValor(v1(3).cargo, "2027-01-01", refCargo("c-tecnico"));
  // Salário individual (exceção rara).
  v1(4).salario_excecao.push({ id: "vs-4", inicio: "2026-03-01", fim: null, valor: { valor_centavos: 310_000, motivo: "Acordo individual" } });
  // Desligados.
  for (const [n, fim] of [[10, "2026-04-30"], [17, "2025-11-15"], [21, "2026-10-31"]] as const) {
    v1(n).encerramento = fim;
    v1(n).motivo_encerramento = "Pedido de demissão";
  }
  // Legado sem data de encerramento.
  v1(24).encerramento_desconhecido = true;
  // Readmitida: primeiro vínculo de 2019 a 2021, novo desde 03/2026.
  const vr = v1(6);
  vr.inicio = "2019-02-04";
  vr.cargo[0]!.inicio = vr.inicio;
  vr.escala[0]!.inicio = vr.inicio;
  vr.encerramento = "2021-08-31";
  vr.motivo_encerramento = "Fim de contrato";
  p(6).vinculos.unshift({
    ...structuredClone(vr),
    id: "v-p-06-2",
    numero: 2,
    inicio: "2026-03-02",
    encerramento: null,
    motivo_encerramento: null,
    cargo: [{ id: "vc-p-06-2", inicio: "2026-03-02", fim: null, valor: refCargo("c-cuidador") }],
    escala: [{ id: "ve-p-06-2", inicio: "2026-03-02", fim: null, valor: { tipo: "plantao_12x36", equipe: refEquipe("e-pl1d") } }],
  });

  const banco: Banco = { hoje, pessoas, cargos: CARGOS, equipes: EQUIPES, seq: 100 };
  for (const pessoa of pessoas) pessoa.historico = derivarHistorico(pessoa);
  return banco;
}

/** Mudança: fecha a vigência aberta na véspera e abre outra (vigência `[inicio, fim)`, `fim` = 1º dia fora). */
function mudarValor<T>(lista: Vigencia<T>[], aPartirDe: string, valor: T) {
  const aberta = lista.find((x) => x.inicio <= aPartirDe && (x.fim === null || aPartirDe < x.fim)) ?? lista.at(-1)!;
  const fimAntigo = aberta.fim;
  aberta.fim = aPartirDe;
  lista.push({ id: `vg-${lista.length}-${aPartirDe}`, inicio: aPartirDe, fim: fimAntigo, valor });
  lista.sort((a, b) => a.inicio.localeCompare(b.inicio));
}

function vigenteEm<T>(lista: Vigencia<T>[], d: string): Vigencia<T> | undefined {
  return lista.find((x) => x.inicio <= d && (x.fim === null || d < x.fim));
}

function ativoEm(v: Vinculo, d: string): boolean {
  return (v.inicio === null || v.inicio <= d) && (v.encerramento === null || d <= v.encerramento);
}

function derivarHistorico(p: PessoaInterna): EventoHistorico[] {
  const eventos: EventoHistorico[] = [];
  const reg = (d: string) => `${d}T13:00:00.000Z`;
  for (const v of [...p.vinculos].reverse()) {
    if (v.inicio) {
      eventos.push({
        id: `h-${v.id}-a`,
        data: v.inicio,
        registrado_em: reg(v.inicio),
        acao: v.numero > 1 ? "readmissao" : "criacao",
        campo: "vinculo",
        antes: null,
        depois: `${v.tipo.toUpperCase()} · ${v.cargo[0]!.valor.nome}`,
        usuario: "Ana Sintética",
        motivo: null,
      });
    }
    for (const [campo, lista] of [["cargo", v.cargo], ["escala", v.escala]] as const) {
      for (let i = 1; i < lista.length; i++) {
        const antes = lista[i - 1]!.valor as Ref | Escala;
        const depois = lista[i]!.valor as Ref | Escala;
        eventos.push({
          id: `h-${lista[i]!.id}`,
          data: lista[i]!.inicio,
          registrado_em: reg("2026-05-20"),
          acao: lista[i]!.inicio > "2026-12-07" ? "agendada" : "mudanca",
          campo,
          antes: "nome" in antes ? antes.nome : (antes.equipe?.codigo ?? "—"),
          depois: "nome" in depois ? depois.nome : (depois.equipe?.codigo ?? "—"),
          usuario: "Ana Sintética",
          motivo: null,
        });
      }
    }
    if (v.encerramento) {
      eventos.push({
        id: `h-${v.id}-d`,
        data: v.encerramento,
        registrado_em: reg(v.encerramento),
        acao: "desligamento",
        campo: "vinculo",
        antes: null,
        depois: null,
        usuario: "Ana Sintética",
        motivo: v.motivo_encerramento,
      });
    }
  }
  eventos.push(...(p.extras ?? []));
  return eventos.sort((a, b) => b.data.localeCompare(a.data) || b.registrado_em.localeCompare(a.registrado_em));
}
type Ref = { id: string; nome: string };

function situacaoEm(p: PessoaInterna, d: string): Situacao | null {
  const iniciados = p.vinculos.filter((v) => v.inicio === null || v.inicio <= d);
  if (iniciados.length === 0) return null;
  if (iniciados.some((v) => ativoEm(v, d))) {
    return iniciados.some((v) => ativoEm(v, d) && v.encerramento_desconhecido && d > "2025-06-30") ? "desconhecida" : "ativo";
  }
  return "desligado";
}

function vinculoDe(p: PessoaInterna, d: string): Vinculo | undefined {
  return p.vinculos.find((v) => ativoEm(v, d) && (v.inicio === null || v.inicio <= d)) ?? p.vinculos.find((v) => v.inicio === null || v.inicio <= d);
}

function agendadasDe(v: Vinculo, d: string): Agendada[] {
  return [
    ...v.cargo.filter((x) => x.inicio > d).map((x) => ({ campo: "cargo" as const, valor: x.valor.nome, a_partir_de: x.inicio })),
    ...v.escala.filter((x) => x.inicio > d).map((x) => ({ campo: "escala" as const, valor: x.valor.equipe?.codigo ?? "—", a_partir_de: x.inicio })),
  ];
}

export function linha(p: PessoaInterna, d: string): PessoaLinha | null {
  const situacao = situacaoEm(p, d);
  if (!situacao) return null;
  const v = vinculoDe(p, d)!;
  // Desligado: mostra o cargo e a equipe do último dia do vínculo.
  const ref = situacao === "desligado" && v.encerramento ? v.encerramento : d;
  const cargo = vigenteEm(v.cargo, ref) ?? v.cargo.at(-1);
  const escala = vigenteEm(v.escala, ref) ?? v.escala.at(-1);
  return {
    id: p.id,
    nome: p.nome,
    apelido: p.apelido,
    situacao,
    vinculo: { id: v.id, tipo: v.tipo, inicio: v.inicio, encerramento: v.encerramento, numero: v.numero },
    cargo: cargo?.valor ?? null,
    equipe: escala?.valor.equipe ?? null,
    telefone: p.telefone,
    nascimento: p.nascimento,
    cpf_mascarado: mascararCpf(p.cpf),
    agendadas: agendadasDe(v, d),
  };
}

export function perfil(b: Banco, p: PessoaInterna): PessoaPerfil {
  const { cpf, alterado_por: _, alterado_em: __, extras: ___, ...resto } = p;
  return {
    ...resto,
    cpf_mascarado: mascararCpf(cpf),
    situacao: situacaoEm(p, b.hoje) ?? "ativo",
    vinculos: p.vinculos.map((v) => {
      const exc = vigenteEm(v.salario_excecao, b.hoje);
      const cargo = b.cargos.find((c) => c.id === (vigenteEm(v.cargo, b.hoje) ?? v.cargo.at(-1))?.valor.id);
      return {
        ...v,
        salario_efetivo: exc
          ? { valor_centavos: exc.valor.valor_centavos, origem: "individual" }
          : cargo?.salario_centavos
            ? { valor_centavos: cargo.salario_centavos, origem: "cargo" }
            : null,
      };
    }),
  };
}

function normalizar(t: string) {
  return t.normalize("NFD").replace(/\p{M}/gu, "").toLocaleLowerCase("pt-BR");
}

const VISOES: Record<string, (l: PessoaLinha) => boolean> = {
  equipe_atual: (l) => l.situacao !== "desligado" && l.vinculo?.tipo !== "externo_extra",
  externos: (l) => l.vinculo?.tipo === "externo_extra",
  desligados: (l) => l.situacao === "desligado",
  todos: () => true,
};

function json(status: number, corpo?: unknown): Resposta {
  return { status, corpo };
}

/** Rotas do servidor falso. As chaves usam `:param` para os segmentos variáveis. */
export function rotasPessoas(b: Banco, usuario = "Ana Sintética"): Record<string, Manipulador> {
  const achar = (id: string) => b.pessoas.find((p) => p.id === id);
  const acharVinculo = (id: string) => {
    for (const p of b.pessoas) {
      const v = p.vinculos.find((x) => x.id === id);
      if (v) return { p, v };
    }
    return undefined;
  };
  const registrar = (p: PessoaInterna) => {
    p.historico = derivarHistorico(p);
  };
  const extra = (p: PessoaInterna, e: Pick<EventoHistorico, "acao" | "campo" | "antes" | "depois" | "data" | "motivo">) => {
    (p.extras ??= []).push({ ...e, id: `hx-${++b.seq}`, registrado_em: new Date().toISOString(), usuario });
    registrar(p);
  };

  return {
    "GET /api/v1/pessoas": (req) => {
      const u = new URL(req.url);
      const em = u.searchParams.get("em") ?? b.hoje;
      const visao = VISOES[u.searchParams.get("visao") ?? "equipe_atual"] ?? VISOES.equipe_atual!;
      const busca = normalizar(u.searchParams.get("busca") ?? "");
      const vinculos = u.searchParams.getAll("vinculo");
      const equipes = u.searchParams.getAll("equipe");
      const situacoes = u.searchParams.getAll("situacao");
      const linhas = b.pessoas
        .map((p) => linha(p, em))
        .filter((l): l is PessoaLinha => l !== null)
        .filter(visao)
        .filter((l) => !busca || normalizar(`${l.nome} ${l.apelido ?? ""}`).includes(busca))
        .filter((l) => vinculos.length === 0 || (l.vinculo && vinculos.includes(l.vinculo.tipo)))
        .filter((l) => equipes.length === 0 || (l.equipe && equipes.includes(l.equipe.id)))
        .filter((l) => situacoes.length === 0 || situacoes.includes(l.situacao))
        .sort((x, y) => x.nome.localeCompare(y.nome, "pt-BR"));
      return json(200, linhas);
    },
    "GET /api/v1/pessoas/readmissao": (req) => {
      const termo = new URL(req.url).searchParams.get("busca") ?? "";
      const t = normalizar(termo.trim());
      const digitos = termo.replace(/\D/g, "");
      if (t.length < 3 && digitos.length < 11) return json(200, []);
      const achados: Candidato[] = b.pessoas
        .filter((p) => (digitos.length === 11 ? p.cpf === digitos : normalizar(p.nome).includes(t)))
        .slice(0, 5)
        .map((p) => {
          const v = p.vinculos[0]!;
          return {
            id: p.id,
            nome: p.nome,
            situacao: situacaoEm(p, b.hoje) ?? "ativo",
            encerramento: v.encerramento,
            ultimo_cargo: v.cargo.at(-1)?.valor.nome ?? null,
            ultimo_tipo: v.tipo,
            ultimo_cargo_id: v.cargo.at(-1)?.valor.id ?? null,
            ultima_equipe_id: v.escala.at(-1)?.valor.equipe?.id ?? null,
          };
        });
      return json(200, achados);
    },
    "GET /api/v1/pessoas/:id": (_req, { id }) => {
      const p = achar(id!);
      return p ? json(200, perfil(b, p)) : json(404, { erro: "nao_encontrado", mensagem: "Pessoa não encontrada." });
    },
    "PATCH /api/v1/pessoas/:id": async (req, { id }) => {
      const p = achar(id!);
      if (!p) return json(404, { erro: "nao_encontrado", mensagem: "Pessoa não encontrada." });
      const { campo, valor, versao } = (await req.json()) as { campo: keyof PessoaInterna; valor: string | null; versao: number };
      if (versao !== p.versao) {
        return json(409, {
          erro: "conflito",
          mensagem: "Outra pessoa alterou este cadastro.",
          campo,
          valor_atual: p[campo] ?? null,
          alterado_por: p.alterado_por,
          alterado_em: p.alterado_em,
          versao: p.versao,
        });
      }
      const antes = (p as unknown as Record<string, string | null>)[campo] ?? null;
      (p as unknown as Record<string, unknown>)[campo] = valor;
      p.versao++;
      extra(p, { acao: "mudanca", campo, antes, depois: valor, data: b.hoje, motivo: null });
      p.alterado_por = usuario;
      p.alterado_em = new Date().toISOString();
      return json(200, { versao: p.versao });
    },
    "POST /api/v1/pessoas/:id/revelar": (_req, { id }) => {
      const p = achar(id!);
      return p?.cpf ? json(200, { cpf: formatarCpfCompleto(p.cpf) }) : json(404, { erro: "nao_encontrado", mensagem: "Sem CPF." });
    },
    "POST /api/v1/vinculos/:id/:campo": async (req, { id, campo }) => {
      const achado = acharVinculo(id!);
      if (!achado) return json(404, { erro: "nao_encontrado", mensagem: "Vínculo não encontrado." });
      const { p, v } = achado;
      if (campo === "desligar") {
        const { data: d, motivo } = (await req.json()) as { data: string; motivo: string };
        if (!motivo?.trim()) return json(422, { erro: "motivo_obrigatorio", mensagem: "Informe o motivo do desligamento." });
        v.encerramento = d;
        v.motivo_encerramento = motivo;
        registrar(p);
        return json(204);
      }
      const m = (await req.json()) as { valor: string; a_partir_de: string; tipo: "mudanca" | "correcao"; motivo: string | null };
      if (m.tipo === "correcao" && campo === "salario" && !m.motivo?.trim()) {
        return json(422, { erro: "motivo_obrigatorio", mensagem: "Correção de valor financeiro pede o motivo." });
      }
      const nomeDe = (x: Ref | Escala | { valor_centavos: number } | undefined) =>
        !x ? null : "nome" in x ? x.nome : "valor_centavos" in x ? String(x.valor_centavos) : (x.equipe?.codigo ?? "Sem equipe");
      let antes: string | null = null;
      let depois: string | null = null;
      if (campo === "cargo") {
        const ref = refCargo(m.valor);
        antes = nomeDe(vigenteEm(v.cargo, m.a_partir_de)?.valor);
        depois = ref.nome;
        if (m.tipo === "correcao") vigenteEm(v.cargo, m.a_partir_de)!.valor = ref;
        else mudarValor(v.cargo, m.a_partir_de, ref);
      } else if (campo === "escala") {
        const eq = refEquipe(m.valor || null);
        const valor: Escala = { tipo: eq ? "plantao_12x36" : "expediente_5x2", equipe: eq };
        antes = nomeDe(vigenteEm(v.escala, m.a_partir_de)?.valor);
        depois = nomeDe(valor);
        if (m.tipo === "correcao") vigenteEm(v.escala, m.a_partir_de)!.valor = valor;
        else mudarValor(v.escala, m.a_partir_de, valor);
      } else if (campo === "salario") {
        const valor = { valor_centavos: Number(m.valor), motivo: m.motivo };
        const atual = vigenteEm(v.salario_excecao, m.a_partir_de);
        antes = atual ? String(atual.valor.valor_centavos) : null;
        depois = String(valor.valor_centavos);
        if (m.tipo === "correcao" && atual) atual.valor = valor;
        else if (atual) mudarValor(v.salario_excecao, m.a_partir_de, valor);
        else v.salario_excecao.push({ id: `vs-${++b.seq}`, inicio: m.a_partir_de, fim: null, valor });
      } else return json(404, { erro: "nao_encontrado", mensagem: "Campo desconhecido." });
      if (m.tipo === "correcao" || campo === "salario") extra(p, { acao: m.tipo, campo, antes, depois, data: m.a_partir_de, motivo: m.motivo });
      registrar(p);
      return json(204);
    },
    "POST /api/v1/pessoas": async (req) => {
      const n = (await req.json()) as {
        nome: string;
        cpf: string | null;
        tipo: TipoVinculo;
        inicio: string | null;
        cargo_id: string | null;
        equipe_id: string | null;
        tipo_escala: TipoEscala | null;
        telefone: string | null;
      };
      if (n.cpf && b.pessoas.some((p) => p.cpf === n.cpf)) {
        return json(409, { erro: "cpf_duplicado", mensagem: "Já existe uma pessoa com este CPF." });
      }
      const id = `p-${++b.seq}`;
      const inicio = n.inicio ?? b.hoje;
      const p: PessoaInterna = {
        id,
        versao: 1,
        nome: n.nome,
        nome_social: null,
        apelido: null,
        nascimento: null,
        cpf: n.cpf,
        rg: null,
        telefone: n.telefone,
        email: null,
        endereco: null,
        banco: null,
        observacao: null,
        alterado_por: usuario,
        alterado_em: new Date().toISOString(),
        historico: [],
        vinculos: [
          {
            id: `v-${id}-1`,
            tipo: n.tipo,
            numero: 1,
            inicio: n.tipo === "externo_extra" ? null : inicio,
            encerramento: null,
            encerramento_desconhecido: false,
            motivo_encerramento: null,
            matricula: null,
            cargo: [{ id: `vc-${id}`, inicio, fim: null, valor: refCargo(n.cargo_id ?? "c-plantonista") }],
            escala: [{ id: `ve-${id}`, inicio, fim: null, valor: { tipo: n.tipo_escala ?? "expediente_5x2", equipe: refEquipe(n.equipe_id) } }],
            salario_excecao: [],
            salario_efetivo: null,
          },
        ],
      };
      b.pessoas.push(p);
      registrar(p);
      return json(201, { id });
    },
    "POST /api/v1/pessoas/:id/readmitir": async (req, { id }) => {
      const p = achar(id!);
      if (!p) return json(404, { erro: "nao_encontrado", mensagem: "Pessoa não encontrada." });
      const n = (await req.json()) as {
        tipo: TipoVinculo;
        inicio: string | null;
        cargo_id: string | null;
        equipe_id: string | null;
        tipo_escala: TipoEscala | null;
        encerramento_anterior?: string | null;
      };
      const inicio = n.inicio ?? b.hoje;
      const anterior = p.vinculos[0]!;
      if (anterior.encerramento === null) {
        if (!anterior.encerramento_desconhecido) {
          return json(409, { erro: "vinculo_aberto", mensagem: "Esta pessoa ainda tem um vínculo em aberto." });
        }
        if (n.encerramento_anterior) {
          anterior.encerramento = n.encerramento_anterior;
          anterior.encerramento_desconhecido = false;
          anterior.motivo_encerramento = "Não informado (legado)";
        }
      }
      p.vinculos.unshift({
        id: `v-${id}-${anterior.numero + 1}`,
        tipo: n.tipo,
        numero: anterior.numero + 1,
        inicio,
        encerramento: null,
        encerramento_desconhecido: false,
        motivo_encerramento: null,
        matricula: null,
        cargo: [{ id: `vc-${id}-${anterior.numero + 1}`, inicio, fim: null, valor: refCargo(n.cargo_id ?? "c-cuidador") }],
        escala: [{ id: `ve-${id}-${anterior.numero + 1}`, inicio, fim: null, valor: { tipo: n.tipo_escala ?? "expediente_5x2", equipe: refEquipe(n.equipe_id) } }],
        salario_excecao: [],
        salario_efetivo: null,
      });
      registrar(p);
      return json(201, { id });
    },
    "GET /api/v1/cargos": () => json(200, b.cargos),
    "GET /api/v1/equipes": () => json(200, b.equipes),
  };
}

/** Resolve "MÉTODO /caminho" contra as chaves com `:param`. */
export function casarRota(rotas: Record<string, Manipulador>, metodo: string, caminho: string) {
  const exata = rotas[`${metodo} ${caminho}`];
  if (exata) return { manipulador: exata, params: {} };
  const partes = caminho.split("/");
  for (const [chave, manipulador] of Object.entries(rotas)) {
    const [m, padrao] = chave.split(" ") as [string, string];
    if (m !== metodo) continue;
    const ps = padrao.split("/");
    if (ps.length !== partes.length) continue;
    const params: Record<string, string> = {};
    if (ps.every((s, i) => (s.startsWith(":") ? ((params[s.slice(1)] = decodeURIComponent(partes[i]!)), true) : s === partes[i]))) {
      return { manipulador, params };
    }
  }
  return undefined;
}
