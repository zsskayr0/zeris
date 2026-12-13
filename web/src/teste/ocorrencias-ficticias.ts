// Ocorrências FICTÍCIAS (F2, fatia 1), imitando o contrato do Backend (grade.rs, ocorrencias.rs): grade por competência,
// prévia de impacto derivada da escala, criar/editar/excluir/desfazer de um nível, sugestão de pessoa (escalados
// primeiro), extras (D31) com padrão do parâmetro e motivo, fornecedores e parâmetros. Nunca valores de VA/VT/folha.
// Regra da escala, como na escala-ficticia.ts: a equipe trabalha no dia D se `(D − âncora) mod 2 = 0`; o expediente 5x2
// é de segunda a sexta. Só dados fictícios.
import type {
  AvisoOcorrencia,
  DadosOcorrencia,
  DiaAfetado,
  EfeitoOcorrencia,
  Fornecedor,
  Impacto,
  LinhaGrade,
  ModalidadeExtra,
  Parametro,
  PessoaSugerida,
  RefOcorrencia,
} from "@/api/ocorrencias";
import { ehExtra, MODALIDADES, PARAMETRO_DA_MODALIDADE } from "@/api/ocorrencias";
import type { Banco, Manipulador, Resposta } from "@/teste/pessoas-ficticias";

type Papel = "direcao" | "administrativo" | "consulta";
type Linha = { inicio: string; fim?: string | null };

type OcorrenciaInterna = {
  id: string;
  seq: number;
  pessoa_id: string | null;
  dados: DadosOcorrencia;
  origem: string;
  anexos: number;
  versao: number;
  excluida: boolean;
  /** O que a planilha do Sentinela dizia (só nas importadas). */
  legado?: LinhaGrade["legado"];
};
type ExternoNovo = { id: string; nome: string; telefone: string; vinculo_id: string };

export type BancoOcorrencias = {
  ocorrencias: OcorrenciaInterna[];
  fornecedores: Fornecedor[];
  parametros: Parametro[];
  externos: ExternoNovo[];
  /** Um nível de desfazer por ocorrência: o estado antes da última ação (`null` = não existia). */
  desfazer: Map<string, { acao: "criacao" | "edicao" | "exclusao"; antes: OcorrenciaInterna | null }>;
  /** Lotes de colagem (desfeitos de uma vez por `POST /lotes/{id}/desfazer`). */
  lotes: Map<string, string[]>;
  seq: number;
};

const json = (status: number, corpo?: unknown): Resposta => ({ status, corpo });
const invalido = (mensagem: string) => json(422, { erro: "invalido", mensagem });

const somarDias = (d: string, n: number) => {
  const t = new Date(`${d}T12:00:00Z`);
  t.setUTCDate(t.getUTCDate() + n);
  return t.toISOString().slice(0, 10);
};
const diasEntre = (a: string, b: string) => Math.round((Date.parse(`${b}T12:00:00Z`) - Date.parse(`${a}T12:00:00Z`)) / 86_400_000);
const diaDaSemana = (d: string) => new Date(`${d}T12:00:00Z`).getUTCDay();
const vigente = <L extends Linha>(lista: L[], d: string) => lista.find((x) => x.inicio <= d && (x.fim == null || d < x.fim));
const semAcento = (t: string) => t.normalize("NFD").replace(/\p{M}/gu, "").toLocaleLowerCase("pt-BR");
const MESES = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
const ddmm = (d: string) => `${d.slice(8, 10)}/${d.slice(5, 7)}`;

/** Tipos iniciais da F2, com os atalhos da migração 0011 (alguns têm mais de uma letra). */
export const TIPOS_F2 = [
  { id: "to-falta", nome: "Falta", efeito: "falta", atalho: "F", classe_sensibilidade: "geral" },
  { id: "to-falta-parcial", nome: "Falta parcial", efeito: "falta_parcial", atalho: "FP", classe_sensibilidade: "geral" },
  { id: "to-atestado", nome: "Atestado", efeito: "atestado", atalho: "A", classe_sensibilidade: "saude" },
  { id: "to-extra", nome: "Extra", efeito: "extra", atalho: "E", classe_sensibilidade: "geral" },
  { id: "to-feriado", nome: "Feriado trabalhado", efeito: "feriado_trabalhado", atalho: "FT", classe_sensibilidade: "geral" },
  { id: "to-advertencia", nome: "Advertência", efeito: "advertencia", atalho: "ADV", classe_sensibilidade: "disciplinar" },
  { id: "to-suspensao", nome: "Suspensão", efeito: "suspensao", atalho: "SUS", classe_sensibilidade: "disciplinar" },
  { id: "to-anotacao", nome: "Anotação", efeito: "anotacao", atalho: "N", classe_sensibilidade: "geral" },
] as const;

function parametros(): Parametro[] {
  const p = (chave: Parametro["chave"], rotulo: string, unidade: Parametro["unidade"], valor: number): Parametro => {
    // Uma linha anterior (fictícia, mesmo valor) cobre o ano; antes de 2026 não há padrão e o servidor pede o valor.
    const antes = { id: `pa-${chave}-0`, valor, inicio: "2026-01-01", fim: "2026-12-07", motivo: "Valor anterior fictício", criado_em: "2026-01-01T12:00:00.000Z" };
    const linha = { id: `pa-${chave}`, valor, inicio: "2026-12-07", fim: null, motivo: "D31", criado_em: "2026-12-07T12:00:00.000Z" };
    return { chave, rotulo, unidade, vigente: linha, historico: [linha, antes], opcoes: [], aposentado: chave === "extra_interno_holerite_percentual" };
  };
  return [
    p("extra_interno_por_fora", "valor do extra interno por fora", "centavos", 15000),
    p("extra_externo_conhecido", "valor do extra externo conhecido", "centavos", 15000),
    p("extra_externo_emergencia", "valor do extra externo na emergência", "centavos", 15000),
    p("extra_terceirizado", "valor do extra terceirizado", "centavos", 23000),
    p("extra_interno_holerite_percentual", "percentual do extra no contracheque", "percentual", 6067),
    // D36 (regra do extra no contracheque).
    p("extra_holerite_adicional", "adicional do extra no holerite", "percentual", 6067),
    p("extra_holerite_divisor", "divisor do salário-hora", "numero", 220),
    p("extra_holerite_horas", "horas do plantão", "numero", 12),
    // F3, fatia 2: a estratégia da base do 12x36 vem sem valor (o usuário ainda decide).
    {
      chave: "base_12x36_estrategia",
      rotulo: "base do 12x36",
      unidade: "opcao",
      vigente: null,
      historico: [],
      opcoes: [
        { valor: 1, rotulo: "Calendário" },
        { valor: 2, rotulo: "Escala" },
      ],
      aposentado: false,
    },
  ];
}

/** Banco das ocorrências sobre o banco de pessoas; põe os tipos da F2 na lista de tipos e semeia um mês fictício. */
export function criarBancoOcorrencias(b: Banco): BancoOcorrencias {
  for (const t of TIPOS_F2) if (!b.tiposOcorrencia.some((x) => x.id === t.id)) b.tiposOcorrencia.push({ ...t, ativo: true } as never);
  const bo: BancoOcorrencias = {
    ocorrencias: [],
    fornecedores: [{ id: "fo-1", nome: "Cuidados Fictícios Ltda.", documento: null, contato: "Central fictícia", ativo: true, versao: 1, em_uso: 0 }],
    parametros: parametros(),
    externos: [],
    desfazer: new Map(),
    lotes: new Map(),
    seq: 0,
  };
  semear(b, bo);
  return bo;
}

// --- escala --------------------------------------------------------------------------------------------------------

type PessoaB = Banco["pessoas"][number];
type VinculoB = PessoaB["vinculos"][number];

function vinculoEm(p: PessoaB, d: string): VinculoB | undefined {
  return p.vinculos.find((v) => (v.inicio == null || v.inicio <= d) && (v.encerramento == null || d <= v.encerramento)) ?? undefined;
}

/** Plantão ou expediente do vínculo no dia, pela escala vigente; `null` = não trabalha; `undefined` = sem escala. */
function trabalho(b: Banco, v: VinculoB, d: string): DiaAfetado | null | undefined {
  if (v.tipo === "externo_extra") return undefined;
  const e = vigente(v.escala as Array<Linha & { valor: { tipo: string; equipe?: { id: string } | null } }>, d);
  if (!e) return undefined;
  const competencia = d.slice(0, 7);
  if (e.valor.tipo === "plantao_12x36" && e.valor.equipe) {
    const eq = b.equipes.find((x) => x.id === e.valor.equipe!.id);
    const ancora = eq && vigente(eq.ancoras, d)?.data_ancora;
    if (!eq || !ancora) return undefined;
    if (((diasEntre(ancora, d) % 2) + 2) % 2 !== 0) return null;
    return { data: d, competencia, origem: "escala", tipo: "plantao", equipe_codigo: eq.codigo, hora_inicio: eq.hora_inicio, hora_fim: eq.hora_fim };
  }
  if (e.valor.tipo === "expediente_5x2") {
    const s = diaDaSemana(d);
    return s === 0 || s === 6 ? null : { data: d, competencia, origem: "escala", tipo: "expediente", equipe_codigo: null, hora_inicio: "08:00", hora_fim: "17:00" };
  }
  return undefined;
}

const unidade = (dias: DiaAfetado[], n: number) =>
  dias.length && dias.every((d) => d.tipo === "plantao") ? (n === 1 ? "plantão" : "plantões") : n === 1 ? "dia" : "dias";

/** Como `fim_efetivo` do servidor: sem fim vale o próprio início; só o afastamento fica aberto ("sem volta"). */
const ABERTO = "9999-12-31";
const fimEfetivo = (efeito: EfeitoOcorrencia | undefined, d: { inicio: string; fim?: string | null }) =>
  d.fim ?? (efeito === "afastamento" ? ABERTO : d.inicio);

function impacto(b: Banco, efeito: EfeitoOcorrencia, v: VinculoB | undefined, d: DadosOcorrencia): { impacto: Impacto; avisos: AvisoOcorrencia[] } {
  const avisos: AvisoOcorrencia[] = [];
  const aberto = fimEfetivo(efeito, d) === ABERTO;
  const fim = d.fim ?? d.inicio;
  const periodo: string[] = [];
  for (let x = d.inicio; x <= fim && periodo.length < 400; x = somarDias(x, 1)) periodo.push(x);
  let dias: DiaAfetado[] = [];
  let semEscala = false;
  if (aberto) avisos.push("periodo_aberto");
  else if (["extra", "extra_externo", "feriado_trabalhado", "advertencia", "anotacao", "suspensao"].includes(efeito))
    dias = periodo.map((x) => ({ data: x, competencia: x.slice(0, 7), origem: "periodo" }));
  else if (d.dias?.length) dias = d.dias.map((x) => ({ data: x, competencia: x.slice(0, 7), origem: "manual" }));
  else {
    const t = v ? periodo.map((x) => trabalho(b, v, x)) : [undefined];
    if (t.some((x) => x === undefined)) {
      semEscala = true;
      avisos.push("sem_escala");
    } else dias = t.filter((x): x is DiaAfetado => !!x);
  }
  const por = new Map<string, number>();
  for (const x of dias) por.set(x.competencia, (por.get(x.competencia) ?? 0) + 1);
  const por_competencia = [...por].map(([competencia, n]) => ({ competencia, n }));
  const resumo =
    dias.length === 0
      ? "sem dias"
      : por_competencia.length > 1
        ? por_competencia.map((c) => `${MESES[Number(c.competencia.slice(5)) - 1]}: ${c.n}`).join(" · ")
        : `${dias.length} ${unidade(dias, dias.length)}: ${dias.map((x, i) => (i === dias.length - 1 ? ddmm(x.data) : x.data.slice(8))).join(", ")}`;
  return { impacto: { dias, por_competencia, resumo, sem_escala: semEscala }, avisos };
}

// --- rotas ---------------------------------------------------------------------------------------------------------

export function rotasOcorrencias(b: Banco, bo: BancoOcorrencias, papel: Papel): Record<string, Manipulador> {
  const tipo = (id: string | null | undefined) => b.tiposOcorrencia.find((t) => t.id === id);
  /** Padrão vigente na data, como `parametros::vigente`: antes da primeira linha não há padrão. */
  const padraoEm = (m: ModalidadeExtra, data: string) =>
    bo.parametros.find((pa) => pa.chave === PARAMETRO_DA_MODALIDADE[m])?.historico.find((l) => l.inicio <= data && (l.fim == null || data < l.fim))?.valor;
  const pessoa = (id: string | null | undefined) => b.pessoas.find((p) => p.id === id);
  const externo = (id: string | null | undefined) => bo.externos.find((p) => p.id === id);
  const nomeDe = (id: string | null) => pessoa(id)?.nome ?? externo(id)?.nome ?? null;
  const podeEditar = papel !== "consulta";
  const viva = (o: OcorrenciaInterna) => !o.excluida;

  function ref(o: OcorrenciaInterna): RefOcorrencia {
    return { id: o.id, tipo_nome: tipo(o.dados.tipo_id)?.nome ?? "?", inicio: o.dados.inicio, fim: o.dados.fim ?? null };
  }

  function analisar(d: DadosOcorrencia, propria?: string) {
    const t = tipo(d.tipo_id)!;
    const p = pessoa(d.pessoa_id);
    const v = p ? vinculoEm(p, d.inicio) : undefined;
    const r = externo(d.pessoa_id) ? impacto(b, t.efeito, undefined, { ...d, dias: d.dias ?? null }) : impacto(b, t.efeito, v, d);
    if (externo(d.pessoa_id) && (t.efeito === "extra" || t.efeito === "extra_externo")) {
      r.avisos = r.avisos.filter((a) => a !== "sem_escala");
      r.impacto.sem_escala = false;
    }
    // Como o servidor: mesma pessoa (ou mesma empresa), mesmo efeito e alguma data em comum.
    const fim = fimEfetivo(t.efeito, d);
    const forn = d.extra?.fornecedor_id ?? null;
    const duplicatas = bo.ocorrencias
      .filter(viva)
      .filter((o) => o.id !== propria && tipo(o.dados.tipo_id)?.efeito === t.efeito)
      .filter((o) => (d.pessoa_id ? o.pessoa_id === d.pessoa_id : !o.pessoa_id && !!forn && o.dados.extra?.fornecedor_id === forn))
      .filter((o) => o.dados.inicio <= fim && fimEfetivo(tipo(o.dados.tipo_id)?.efeito, o.dados) >= d.inicio)
      .map(ref);
    if (duplicatas.length) r.avisos.push("duplicata_provavel");
    const coberta = bo.ocorrencias.find((o) => o.id === d.cobre_ocorrencia_id);
    if (coberta && !(coberta.dados.inicio <= d.inicio && d.inicio <= (coberta.dados.fim ?? coberta.dados.inicio))) r.avisos.push("cobre_outra_data");
    return { ...r, duplicatas };
  }

  function linha(o: OcorrenciaInterna): LinhaGrade {
    const t = tipo(o.dados.tipo_id)!;
    const p = pessoa(o.pessoa_id);
    const v = p ? vinculoEm(p, o.dados.inicio) : undefined;
    const esc = v && vigente(v.escala as Array<Linha & { valor: { equipe?: { codigo?: string } | null } }>, o.dados.inicio);
    const x = o.dados.extra;
    const coberta = bo.ocorrencias.find((c) => c.id === o.dados.cobre_ocorrencia_id && viva(c));
    const padrao = x ? padraoEm(x.modalidade, o.dados.inicio) : null;
    const a = analisar(o.dados, o.id);
    return {
      id: o.id,
      pessoa_id: o.pessoa_id,
      pessoa_nome: nomeDe(o.pessoa_id),
      vinculo_id: v?.id ?? externo(o.pessoa_id)?.vinculo_id ?? null,
      matricula: v?.matricula ?? null,
      equipe_codigo: esc?.valor.equipe?.codigo ?? null,
      tipo_id: t.id,
      tipo_nome: t.nome,
      efeito: t.efeito,
      completa: true,
      inicio: o.dados.inicio,
      fim: o.dados.fim ?? null,
      minutos: o.dados.minutos ?? null,
      observacao: o.dados.observacao ?? null,
      origem: o.origem,
      legado: o.legado ?? null,
      cobre: coberta ? ref(coberta) : null,
      extra: x
        ? {
            modalidade: x.modalidade,
            modalidade_rotulo: MODALIDADES.find((m) => m.valor === x.modalidade)!.rotulo,
            valor_centavos: x.modalidade === "interno_holerite" ? null : (x.valor_centavos ?? padrao ?? null),
            percentual: x.modalidade === "interno_holerite" ? (x.percentual ?? padrao ?? null) : null,
            padrao: padrao ?? null,
            valor_motivo: x.valor_motivo ?? null,
            fornecedor_id: x.fornecedor_id ?? null,
            fornecedor_nome: bo.fornecedores.find((f) => f.id === x.fornecedor_id)?.nome ?? null,
            pagamento: x.modalidade === "interno_holerite" ? null : (x.pagamento ?? "a_pagar"),
            pago_em: x.pago_em ?? null,
          }
        : null,
      anexos: o.anexos,
      sem_anexo: t.efeito === "atestado" && o.anexos === 0,
      impacto: a.impacto,
      avisos: a.avisos,
      dados: { ...o.dados, versao: o.versao },
      versao: o.versao,
    };
  }

  /** Mesma validação do servidor, no essencial. */
  function validar(d: DadosOcorrencia, novoExterno: boolean, atual?: OcorrenciaInterna): string | null {
    const t = tipo(d.tipo_id);
    if (!t || !t.ativo) return "tipo de ocorrência inexistente";
    if (!/^\d{4}-\d{2}-\d{2}$/.test(d.inicio)) return "data inválida";
    if (d.fim && d.fim < d.inicio) return "o fim é antes do início";
    const extra = t.efeito === "extra" || t.efeito === "extra_externo";
    if (!extra && d.extra) return "dados de extra só nos tipos de extra";
    if (extra && !d.extra) return "informe o tipo de extra";
    const x = d.extra;
    const m = x?.modalidade;
    if (!d.pessoa_id && !novoExterno && m !== "terceirizado") return extra ? "informe a pessoa que fez o extra" : "informe a pessoa";
    if (x && m) {
      const ehExterno = novoExterno || !!externo(d.pessoa_id) || vinculoEm(pessoa(d.pessoa_id)!, d.inicio)?.tipo === "externo_extra";
      if ((m === "interno_holerite" || m === "interno_por_fora") && d.pessoa_id && ehExterno) return "extra interno é de funcionário da casa; esta pessoa é externa";
      if ((m === "externo_conhecido" || m === "externo_emergencia") && !ehExterno) return "extra externo é de pessoa de fora (cadastro de externo)";
      if (m === "terceirizado" && !x.fornecedor_id) return "informe a empresa do terceirizado";
      if (m !== "terceirizado" && x.fornecedor_id) return "fornecedor só no extra terceirizado";
      if (m === "interno_holerite" && x.valor_centavos != null)
        return "o interno no contracheque guarda só o percentual; o valor depende da base do dia comum (pendente)";
      if (m !== "interno_holerite" && x.percentual != null) return "percentual só no interno no contracheque";
      const padrao = padraoEm(m as ModalidadeExtra, d.inicio);
      const informado = m === "interno_holerite" ? x.percentual : x.valor_centavos;
      if (informado == null && padrao == null) return "não há valor padrão vigente nesta data: informe o valor";
      const gravado = atual?.dados.extra && (m === "interno_holerite" ? atual.dados.extra.percentual : atual.dados.extra.valor_centavos);
      if (informado != null && padrao != null && informado !== padrao && informado !== gravado && !x.valor_motivo?.trim())
        return "o valor é diferente do padrão: informe o motivo";
      if (x.pagamento === "pago" && !x.pago_em) return "informe o dia do PIX";
    }
    if (d.dias?.some((x) => x < d.inicio || x > (d.fim ?? d.inicio))) return "dia marcado fora do período";
    return null;
  }

  const rotas: Record<string, Manipulador> = {
    "GET /api/v1/ocorrencias": (req) => {
      const q = new URL(req.url).searchParams;
      const comp = q.get("competencia") ?? b.hoje.slice(0, 7);
      const primeiro = `${comp}-01`;
      const [ano, mes] = [Number(comp.slice(0, 4)), Number(comp.slice(5))];
      const ultimoReal = somarDias(mes === 12 ? `${ano + 1}-01-01` : `${ano}-${String(mes + 1).padStart(2, "0")}-01`, -1);
      const sep = (k: string) => q.get(k)?.split(",").filter(Boolean) ?? [];
      const [tipos, efeitos, equipes, origens] = [sep("tipo"), sep("efeito"), sep("equipe"), sep("origem")];
      const itens = bo.ocorrencias
        .filter(viva)
        .filter((o) => o.dados.inicio <= ultimoReal && fimEfetivo(tipo(o.dados.tipo_id)?.efeito, o.dados) >= primeiro)
        .map(linha)
        .filter((l) => !tipos.length || tipos.includes(l.tipo_id!))
        .filter((l) => !efeitos.length || efeitos.includes(l.efeito))
        .filter((l) => !equipes.length || equipes.includes(b.equipes.find((e) => e.codigo === l.equipe_codigo)?.id ?? "-"))
        .filter((l) => !origens.length || origens.includes(l.origem))
        .filter((l) => !q.get("pessoa") || l.pessoa_id === q.get("pessoa"))
        .filter((l) => q.get("sem_anexo") !== "true" || l.sem_anexo)
        .sort((a, c) => a.inicio.localeCompare(c.inicio) || bo.ocorrencias.findIndex((o) => o.id === a.id) - bo.ocorrencias.findIndex((o) => o.id === c.id));
      return json(200, { competencia: comp, itens, total: itens.length, pagina: 1, por_pagina: 500, competencia_fechada: false });
    },
    "GET /api/v1/ocorrencias/sugestoes": (req) => {
      const q = new URL(req.url).searchParams;
      return json(200, sugerir(q.get("texto") ?? "", q.get("data") || b.hoje));
    },
    ...rotasColagem(),
    "POST /api/v1/ocorrencias/:id/anexos": async (req, { id }) => {
      if (!podeEditar) return json(403, { erro: "proibido", mensagem: "a Consulta não anexa" });
      const o = bo.ocorrencias.find((x) => x.id === id && viva(x));
      if (!o) return json(404, { erro: "nao_encontrado", mensagem: "ocorrência inexistente" });
      const { arquivos } = (await req.json()) as { arquivos: Array<{ sha256: string }> };
      if (!arquivos?.length) return invalido("envie ao menos um arquivo");
      o.anexos += 1;
      return json(201, { documento_id: `doc-${++bo.seq}`, duplicata_de: [] });
    },
  };

  function sugerir(textoBruto: string, data: string): PessoaSugerida[] {
    const texto = semAcento(textoBruto).trim();
    const casa: PessoaSugerida[] = b.pessoas.flatMap((p) => {
      const v = vinculoEm(p, data);
      if (!v) return [];
      const esc = vigente(v.escala as Array<Linha & { valor: { equipe?: { codigo?: string } | null } }>, data);
      return [
        {
          pessoa_id: p.id,
          nome: p.nome,
          apelido: p.apelido ?? null,
          vinculo_id: v.id,
          tipo_vinculo: v.tipo,
          matricula: v.matricula ?? null,
          equipe_codigo: esc?.valor.equipe?.codigo ?? null,
          escalado: !!trabalho(b, v, data),
        },
      ];
    });
    const novos: PessoaSugerida[] = bo.externos.map((e) => ({
      pessoa_id: e.id,
      nome: e.nome,
      apelido: null,
      vinculo_id: e.vinculo_id,
      tipo_vinculo: "externo_extra",
      matricula: null,
      equipe_codigo: null,
      escalado: false,
    }));
    const achados = [...casa, ...novos]
      .filter((s) => (texto ? semAcento(`${s.nome} ${s.apelido ?? ""}`).includes(texto) : s.escalado))
      .sort((a, c) => Number(c.escalado) - Number(a.escalado) || a.nome.localeCompare(c.nome, "pt-BR"))
      .slice(0, 8);
    return achados;
  }

  /** Colar linhas: prévia (pessoa por nome exato, senão sugestões; tipo por nome ou atalho) e gravação tudo ou nada. */
  function rotasColagem(): Record<string, Manipulador> {
    const lerDataColada = (t: string, ano: number) => {
      const iso = /^(\d{4})-(\d{2})-(\d{2})$/.exec(t);
      if (iso) return t;
      const br = /^(\d{1,2})\/(\d{1,2})(?:\/(\d{4}))?$/.exec(t);
      if (!br) return null;
      return `${br[3] ?? ano}-${br[2]!.padStart(2, "0")}-${br[1]!.padStart(2, "0")}`;
    };
    return {
      "POST /api/v1/ocorrencias/colar/previa": async (req) => {
        if (!podeEditar) return json(403, { erro: "proibido", mensagem: "a Consulta não lança ocorrências" });
        const { ano, linhas } = (await req.json()) as { ano: number; linhas: Array<{ inicio: string; pessoa: string; tipo: string; fim?: string | null; observacao?: string | null }> };
        const saida = linhas.map((l, i) => {
          const inicio = lerDataColada(l.inicio.trim(), ano);
          const fim = l.fim?.trim() ? lerDataColada(l.fim.trim(), ano) : null;
          const t = b.tiposOcorrencia.find((x) => x.ativo && (semAcento(x.nome) === semAcento(l.tipo) || semAcento(x.atalho ?? "") === semAcento(l.tipo)));
          const candidatos = sugerir(l.pessoa, inicio ?? b.hoje);
          const pessoa = candidatos.find((c) => semAcento(c.nome) === semAcento(l.pessoa.trim())) ?? null;
          const sugestoes = pessoa ? [] : sugerir(l.pessoa.trim().split(/\s+/)[0] ?? "", inicio ?? b.hoje);
          let erro: string | null = null;
          if (!inicio) erro = "data não reconhecida";
          else if (l.fim?.trim() && !fim) erro = "data final não reconhecida";
          else if (!t) erro = "tipo não encontrado";
          else if (ehExtra(t.efeito)) erro = "extra não entra por colagem: lance pela grade";
          else if (!pessoa) erro = "pessoa não encontrada";
          // Como o servidor: os dados parciais vêm mesmo com erro (a interface decide pela ausência de `erro`).
          const dados: DadosOcorrencia | null =
            !inicio || !t ? null : { pessoa_id: pessoa?.pessoa_id ?? null, tipo_id: t.id, inicio, fim, observacao: l.observacao ?? null };
          if (dados && !erro) {
            const e = validar(dados, false);
            if (e) erro = e;
          }
          const a = dados && !erro ? analisar(dados) : null;
          return {
            n: i + 1,
            inicio,
            fim,
            pessoa,
            sugestoes,
            tipo_id: t?.id ?? null,
            tipo_nome: t?.nome ?? null,
            dados,
            impacto: a?.impacto ?? null,
            avisos: a?.avisos ?? [],
            duplicatas: a?.duplicatas ?? [],
            erro,
          };
        });
        return json(200, { linhas: saida, validas: saida.filter((x) => x.dados && !x.erro).length });
      },
      "POST /api/v1/ocorrencias/colar": async (req) => {
        if (!podeEditar) return json(403, { erro: "proibido", mensagem: "a Consulta não lança ocorrências" });
        const { linhas } = (await req.json()) as { linhas: DadosOcorrencia[] };
        if (!linhas.length || linhas.length > 200) return json(422, { erro: "colagem_invalida", mensagem: "de 1 a 200 linhas" });
        const erros = linhas.map((d) => validar(d, false)).filter(Boolean);
        if (erros.length) return json(422, { erro: "colagem_invalida", mensagem: erros[0] });
        const ids = linhas.map((d) => {
          const o: OcorrenciaInterna = { id: `oc-${++bo.seq}`, seq: bo.seq, pessoa_id: d.pessoa_id ?? null, dados: limpar(d), origem: "manual", anexos: 0, versao: 1, excluida: false };
          bo.ocorrencias.push(o);
          return o.id;
        });
        const lote_id = `lo-oc-${++bo.seq}`;
        bo.lotes.set(lote_id, ids);
        return json(201, { lote_id, ids });
      },
      "POST /api/v1/lotes/:id/desfazer": (_req, { id }) => {
        const ids = bo.lotes.get(id!);
        if (!ids) return json(409, { erro: "nada_a_desfazer", mensagem: "lote inexistente ou já desfeito" });
        bo.lotes.delete(id!);
        for (const o of bo.ocorrencias) if (ids.includes(o.id)) o.excluida = true;
        return json(200, { id, desfeitos: ids.length });
      },
    };
  }

  return {
    ...rotas,
    "POST /api/v1/ocorrencias/previa": async (req) => {
      const { dados, ocorrencia_id } = (await req.json()) as { dados: DadosOcorrencia; ocorrencia_id?: string };
      if (!tipo(dados.tipo_id)) return invalido("tipo de ocorrência inexistente");
      const a = analisar(dados, ocorrencia_id);
      return json(200, { impacto: a.impacto, avisos: a.avisos, duplicatas: a.duplicatas });
    },
    "POST /api/v1/ocorrencias": async (req) => {
      if (!podeEditar) return json(403, { erro: "proibido", mensagem: "a Consulta não lança ocorrências" });
      const corpo = (await req.json()) as DadosOcorrencia & { externo_novo?: { nome: string; telefone: string; pix_chave: string } };
      const { externo_novo, ...dados } = corpo;
      const erro = validar(dados, !!externo_novo);
      if (erro) return invalido(erro);
      if (externo_novo) {
        if (!externo_novo.nome.trim() || !externo_novo.telefone.trim() || !externo_novo.pix_chave?.trim())
          return invalido("O externo precisa de telefone e chave de pagamento (PIX).");
        const e = { id: `px-${++bo.seq}`, nome: externo_novo.nome.trim(), telefone: externo_novo.telefone.trim(), vinculo_id: `vx-${bo.seq}` };
        bo.externos.push(e);
        dados.pessoa_id = e.id;
      }
      const o: OcorrenciaInterna = { id: `oc-${++bo.seq}`, seq: bo.seq, pessoa_id: dados.pessoa_id ?? null, dados: limpar(dados), origem: "manual", anexos: 0, versao: 1, excluida: false };
      bo.ocorrencias.push(o);
      bo.desfazer.set(o.id, { acao: "criacao", antes: null });
      const a = analisar(o.dados, o.id);
      return json(200, { id: o.id, pessoa_id: o.pessoa_id, versao: o.versao, ...a });
    },
    "PUT /api/v1/ocorrencias/:id": async (req, { id }) => {
      if (!podeEditar) return json(403, { erro: "proibido", mensagem: "a Consulta não lança ocorrências" });
      const o = bo.ocorrencias.find((x) => x.id === id && viva(x));
      if (!o) return json(404, { erro: "nao_encontrado", mensagem: "ocorrência inexistente" });
      const dados = (await req.json()) as DadosOcorrencia;
      if (dados.versao !== o.versao) return json(409, { erro: "conflito", mensagem: "outra pessoa alterou esta ocorrência; recarregue" });
      const erro = validar(dados, false, o);
      if (erro) return invalido(erro);
      bo.desfazer.set(o.id, { acao: "edicao", antes: structuredClone(o) });
      o.dados = limpar({ ...dados, pessoa_id: dados.pessoa_id ?? o.pessoa_id });
      o.pessoa_id = o.dados.pessoa_id ?? null;
      o.versao += 1;
      return json(200, { id: o.id, pessoa_id: o.pessoa_id, versao: o.versao, ...analisar(o.dados, o.id) });
    },
    "POST /api/v1/ocorrencias/:id/excluir": (_req, { id }) => {
      if (!podeEditar) return json(403, { erro: "proibido", mensagem: "a Consulta não lança ocorrências" });
      const o = bo.ocorrencias.find((x) => x.id === id && viva(x));
      if (!o) return json(404, { erro: "nao_encontrado", mensagem: "ocorrência inexistente" });
      if (bo.ocorrencias.some((x) => viva(x) && x.dados.cobre_ocorrencia_id === o.id))
        return json(409, { erro: "ocorrencia_coberta", mensagem: "um extra cobre esta ausência; desfaça a ligação antes" });
      bo.desfazer.set(o.id, { acao: "exclusao", antes: structuredClone(o) });
      o.excluida = true;
      return json(200, { id: o.id });
    },
    "POST /api/v1/ocorrencias/:id/desfazer": (_req, { id }) => {
      const passo = bo.desfazer.get(id!);
      const i = bo.ocorrencias.findIndex((x) => x.id === id);
      if (!passo || i < 0) return json(409, { erro: "nada_a_desfazer", mensagem: "não há o que desfazer nesta ocorrência" });
      bo.desfazer.delete(id!);
      if (passo.acao === "criacao") bo.ocorrencias[i]!.excluida = true;
      else bo.ocorrencias[i] = { ...passo.antes!, versao: bo.ocorrencias[i]!.versao + 1 };
      const o = bo.ocorrencias[i]!;
      return json(200, { id, desfeita: passo.acao, linha: viva(o) ? linha(o) : null });
    },
    "GET /api/v1/fornecedores": () =>
      json(200, bo.fornecedores.map((f) => ({ ...f, em_uso: bo.ocorrencias.filter((o) => viva(o) && o.dados.extra?.fornecedor_id === f.id).length }))),
    "POST /api/v1/fornecedores": async (req) => {
      if (!podeEditar) return json(403, { erro: "proibido", mensagem: "só quem edita dados" });
      const d = (await req.json()) as { nome: string; documento?: string | null; contato?: string | null };
      if (bo.fornecedores.some((f) => semAcento(f.nome) === semAcento(d.nome))) return json(409, { erro: "fornecedor_existente", mensagem: "já existe um fornecedor com este nome" });
      const f = { id: `fo-${++bo.seq}`, nome: d.nome, documento: d.documento ?? null, contato: d.contato ?? null, ativo: true, versao: 1, em_uso: 0 };
      bo.fornecedores.push(f);
      return json(201, f);
    },
    "PATCH /api/v1/fornecedores/:id": async (req, { id }) => {
      if (!podeEditar) return json(403, { erro: "proibido", mensagem: "só quem edita dados" });
      const f = bo.fornecedores.find((x) => x.id === id);
      if (!f) return json(404, { erro: "nao_encontrado", mensagem: "fornecedor inexistente" });
      const d = (await req.json()) as Partial<Fornecedor> & { versao: number };
      if (d.versao !== f.versao) return json(409, { erro: "registro_alterado", mensagem: "outra pessoa alterou este fornecedor; recarregue" });
      Object.assign(f, Object.fromEntries(Object.entries(d).filter(([k, v]) => k !== "versao" && v !== undefined)), { versao: f.versao + 1 });
      return json(200, f);
    },
    "GET /api/v1/parametros": () => json(200, bo.parametros),
    "PUT /api/v1/parametros/:chave": async (req, { chave }) => {
      if (papel !== "direcao") return json(403, { erro: "proibido", mensagem: "só a Direção altera os valores" });
      const p = bo.parametros.find((x) => x.chave === chave);
      if (!p) return json(404, { erro: "nao_encontrado", mensagem: "parâmetro inexistente" });
      if (p.aposentado) return json(422, { erro: "parametro_aposentado", mensagem: "este parâmetro não recebe valor novo" });
      const d = (await req.json()) as { valor: number; a_partir_de: string; motivo?: string | null };
      if (p.vigente && d.a_partir_de <= p.vigente.inicio)
        return json(422, { erro: "vigencia_anterior", mensagem: "a data é anterior ao início do valor vigente" });
      if (p.vigente) p.historico = p.historico.map((l) => (l.id === p.vigente!.id ? { ...l, fim: d.a_partir_de } : l));
      const linha = { id: `pa-${++bo.seq}`, valor: d.valor, inicio: d.a_partir_de, fim: null, motivo: d.motivo ?? null, criado_em: `${b.hoje}T12:00:00.000Z` };
      p.historico = [linha, ...p.historico];
      p.vigente = linha;
      return json(200, p);
    },
    "GET /api/v1/ocorrencia-tipos": () =>
      json(200, b.tiposOcorrencia.map((t) => ({ ...t, em_uso: bo.ocorrencias.filter((o) => viva(o) && o.dados.tipo_id === t.id).length }))),
    "POST /api/v1/ocorrencia-tipos": async (req) => {
      if (!podeEditar) return json(403, { erro: "proibido", mensagem: "só quem edita dados" });
      const d = (await req.json()) as { nome: string; efeito: EfeitoOcorrencia; classe_sensibilidade: string; atalho?: string | null };
      if (b.tiposOcorrencia.some((t) => semAcento(t.nome) === semAcento(d.nome))) return json(409, { erro: "tipo_existente", mensagem: "já existe um tipo com este nome" });
      const t = { id: `to-${++bo.seq}`, nome: d.nome, efeito: d.efeito, classe_sensibilidade: d.classe_sensibilidade, atalho: d.atalho ?? null, ativo: true };
      b.tiposOcorrencia.push(t as never);
      return json(201, { ...t, em_uso: 0 });
    },
    "PATCH /api/v1/ocorrencia-tipos/:id": async (req, { id }) => {
      if (!podeEditar) return json(403, { erro: "proibido", mensagem: "só quem edita dados" });
      const t = b.tiposOcorrencia.find((x) => x.id === id);
      if (!t) return json(404, { erro: "nao_encontrado", mensagem: "tipo inexistente" });
      const d = (await req.json()) as { nome?: string; efeito?: EfeitoOcorrencia; atalho?: string | null; ativo?: boolean; classe_sensibilidade?: string };
      const emUso = bo.ocorrencias.some((o) => o.dados.tipo_id === id);
      if (d.efeito && d.efeito !== t.efeito && emUso) return json(409, { erro: "efeito_travado", mensagem: "o efeito não muda depois do primeiro uso" });
      Object.assign(t, Object.fromEntries(Object.entries(d).filter(([, v]) => v !== undefined && v !== null)), d.atalho === "" ? { atalho: null } : {});
      return json(200, { ...t, em_uso: bo.ocorrencias.filter((o) => viva(o) && o.dados.tipo_id === id).length });
    },
  };
}

function limpar(d: DadosOcorrencia): DadosOcorrencia {
  const { versao: _v, anterior: _a, ...resto } = d;
  return structuredClone(resto);
}

/** Um mês fictício: faltas, atestados (um cruzando a virada), os 5 tipos de extra e anotações. */
function semear(b: Banco, bo: BancoOcorrencias) {
  const comp = b.hoje.slice(0, 7);
  const dia = (n: number) => `${comp}-${String(n).padStart(2, "0")}`;
  const anterior = somarDias(`${comp}-01`, -1);
  const internos = b.pessoas.filter((p) => p.vinculos.some((v) => v.tipo !== "externo_extra" && v.encerramento == null));
  const externos = b.pessoas.filter((p) => p.vinculos.some((v) => v.tipo === "externo_extra"));
  const add = (pessoa: PessoaB | null, d: Omit<DadosOcorrencia, "pessoa_id">, anexos = 0) => {
    const o: OcorrenciaInterna = {
      id: `oc-${++bo.seq}`,
      seq: bo.seq,
      pessoa_id: pessoa?.id ?? null,
      dados: { ...d, pessoa_id: pessoa?.id ?? null },
      origem: "manual",
      anexos,
      versao: 1,
      excluida: false,
    };
    bo.ocorrencias.push(o);
    return o;
  };
  const [p1, p2, p3, p4, p5, p6] = internos;
  const atestado = add(p1!, { tipo_id: "to-atestado", inicio: somarDias(anterior, -2), fim: dia(2) }, 1);
  const falta = add(p2!, { tipo_id: "to-falta", inicio: dia(3) });
  add(p3!, { tipo_id: "to-atestado", inicio: dia(4), fim: dia(5) });
  add(p4!, { tipo_id: "to-falta-parcial", inicio: dia(5), minutos: 120, observacao: "Saiu mais cedo" });
  add(p5!, { tipo_id: "to-extra", inicio: dia(3), cobre_ocorrencia_id: falta.id, extra: { modalidade: "interno_por_fora", pagamento: "pago", pago_em: dia(4) } });
  add(p6!, { tipo_id: "to-extra", inicio: dia(1), cobre_ocorrencia_id: atestado.id, extra: { modalidade: "interno_holerite" } });
  if (externos[0]) add(externos[0], { tipo_id: "to-extra", inicio: dia(2), extra: { modalidade: "externo_conhecido" } });
  if (externos[1]) add(externos[1], { tipo_id: "to-extra", inicio: dia(4), extra: { modalidade: "externo_emergencia", valor_centavos: 18000, valor_motivo: "Chamado de madrugada" } });
  add(null, { tipo_id: "to-extra", inicio: dia(5), extra: { modalidade: "terceirizado", fornecedor_id: "fo-1" } });
  add(p2!, { tipo_id: "to-anotacao", inicio: dia(6), observacao: "Conversa sobre pontualidade" });
}
