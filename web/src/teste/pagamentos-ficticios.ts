// Falso da F3, fatia 1 (livro de pagamentos, extras e avulsos, prévia de impacto), no contrato gerado. A série de
// elegibilidade do vínculo fica na ficha (ficha-ficticia.ts). Imita as regras que a tela precisa ver: estorno de
// estorno recusado, extra quitado uma vez só, quitação só do mesmo beneficiário, idempotência por chave, motivo
// obrigatório no estorno, totais sem os pares estornados, data sugerida nos dias 5 e 20 (D31).
import { type Beneficiario, type ExtraLinha, type GrupoExtras, type LancamentoVista, type Natureza, type NovoLancamento, type PedidoQuitacao, rotuloNatureza } from "@/api/pagamentos";
import type { Banco, Manipulador, Resposta } from "@/teste/pessoas-ficticias";

type Papel = "direcao" | "administrativo" | "consulta";
type ExtraInterno = Omit<ExtraLinha, "situacao" | "pagamento"> & { beneficiario: Beneficiario; holerite: boolean; legado: boolean };
/** O lançamento guardado sabe de quem é (pessoa ou fornecedor), para montar o extrato. */
type LancamentoInterno = LancamentoVista & { dono: string };

export type BancoPagamentos = {
  extras: ExtraInterno[];
  lancamentos: LancamentoInterno[];
  /** Respostas já dadas por Idempotency-Key. */
  feitos: Record<string, LancamentoVista>;
  seq: number;
};

const json = (status: number, corpo?: unknown): Resposta => ({ status, corpo });
const invalido = (mensagem: string, erro = "invalido") => json(422, { erro, mensagem });
const proibido = () => json(403, { erro: "proibido", mensagem: "sem permissão" });
const NEGATIVAS: Natureza[] = ["desconto_marmita"];

/** Extras fictícios: dois a pagar da mesma pessoa externa, um por fora, um do contracheque, um terceirizado e um legado. */
export function criarBancoPagamentos(b: Banco): BancoPagamentos {
  const pessoa = (i: number): Beneficiario => ({ tipo: "pessoa", id: b.pessoas[i]!.id, nome: b.pessoas[i]!.nome, pix_chave: null, externo: false });
  const vinculo = (i: number) => b.pessoas[i]!.vinculos[0]?.id ?? null;
  const externa: Beneficiario = { tipo: "pessoa", id: "px-ext", nome: "Rita Externa Fictícia", pix_chave: "rita@exemplo.invalid", externo: true };
  const empresa: Beneficiario = { tipo: "fornecedor", id: "f-1", nome: "Empresa Fictícia de Apoio", pix_chave: null, externo: true };
  const extra = (
    id: string,
    data: string,
    beneficiario: Beneficiario,
    modalidade: ExtraLinha["modalidade"],
    valor: number | null,
    resto: Partial<ExtraInterno> = {},
  ): ExtraInterno => ({
    ocorrencia_id: id,
    data,
    beneficiario,
    modalidade,
    valor_sugerido_centavos: valor,
    vinculo_id: beneficiario.tipo === "pessoa" ? `v-${beneficiario.id}` : null,
    fornecedor_id: beneficiario.tipo === "fornecedor" ? beneficiario.id : null,
    observacao: null,
    holerite: false,
    legado: false,
    ...resto,
  });
  return {
    extras: [
      extra("oc-x1", "2026-12-02", externa, "externo_conhecido", 15_000),
      extra("oc-x2", "2026-12-04", externa, "externo_conhecido", 15_000),
      extra("oc-x3", "2026-12-03", pessoa(1), "interno_por_fora", 12_000, { vinculo_id: vinculo(1), cobre_nome: b.pessoas[4]?.nome ?? null }),
      extra("oc-x4", "2026-12-05", pessoa(2), "interno_holerite", null, {
        vinculo_id: vinculo(2),
        holerite: true,
        holerite_a_definir: "O cargo não está marcado para extra no contracheque.",
      }),
      // D36: 2.000,00 ÷ 220 × 12 × 1,6067 = 175,28.
      extra("oc-x7", "2026-12-07", pessoa(2), "interno_holerite", 17_528, {
        vinculo_id: vinculo(2),
        holerite: true,
        calculo_holerite: {
          regra: "extra_holerite_v1",
          cargo_id: "c-ficticio",
          cargo_nome: "Cargo Fictício",
          salario_centavos: 200_000,
          divisor: 220,
          horas: 12,
          adicional: 6067,
          valor_centavos: 17_528,
        },
      }),
      extra("oc-x5", "2026-12-06", empresa, "terceirizado", 18_000),
      extra("oc-x6", "2026-11-20", pessoa(3), "interno_por_fora", 12_000, { vinculo_id: vinculo(3), legado: true, pago_em: "2026-11-25" }),
    ],
    lancamentos: [],
    feitos: {},
    seq: 0,
  };
}

/** Próximo dia 5 ou 20 a partir de `d` (D31). */
function proximo5ou20(d: string): string {
  const [a, m, dia] = d.split("-").map(Number) as [number, number, number];
  const mm = (x: number) => String(x).padStart(2, "0");
  if (dia <= 5) return `${a}-${mm(m)}-05`;
  if (dia <= 20) return `${a}-${mm(m)}-20`;
  return m === 12 ? `${a + 1}-01-05` : `${a}-${mm(m + 1)}-05`;
}

export function rotasPagamentos(b: Banco, bp: BancoPagamentos, papel: Papel): Record<string, Manipulador> {
  const ver = papel !== "consulta";
  const lancar = papel === "direcao";
  const quitador = (oc: string) => bp.lancamentos.find((l) => !l.estorno_de && !l.estornado_por && l.ocorrencias.includes(oc));
  const situacao = (e: ExtraInterno): ExtraLinha["situacao"] =>
    quitador(e.ocorrencia_id) ? "pago" : e.legado ? "pago_legado" : e.holerite ? "a_pagar_holerite" : "a_pagar";
  const linha = (e: ExtraInterno): ExtraLinha => {
    const { beneficiario: _b, holerite: _h, legado: _l, ...resto } = e;
    const l = quitador(e.ocorrencia_id);
    return { ...resto, situacao: situacao(e), pagamento: l ? { lancamento_id: l.id, data: l.data, valor_centavos: e.valor_sugerido_centavos ?? 0 } : null };
  };
  const donoDoVinculo = (vinculo: string | null | undefined) => b.pessoas.find((p) => p.vinculos.some((v) => v.id === vinculo))?.id ?? null;
  const novo = (l: Omit<LancamentoInterno, "id" | "criado_em" | "criado_por" | "estorno_de" | "estornado_por" | "natureza_rotulo" | "do_fechamento">): LancamentoInterno => {
    const x: LancamentoInterno = { ...l, do_fechamento: false, natureza_rotulo: rotuloNatureza(l.natureza), id: `l-${++bp.seq}`, criado_em: `${b.hoje}T12:00:00.000Z`, criado_por: "Pessoa Sintética", estorno_de: null, estornado_por: null };
    bp.lancamentos.push(x);
    return x;
  };
  const vista = ({ dono: _d, ...l }: LancamentoInterno): LancamentoVista => l;
  const idempotente = (req: Request, fazer: () => Resposta): Resposta => {
    const chave = req.headers.get("Idempotency-Key");
    if (chave && bp.feitos[chave]) return json(201, bp.feitos[chave]);
    const r = fazer();
    if (chave && r.status < 300) bp.feitos[chave] = r.corpo as LancamentoVista;
    return r;
  };

  return {
    "GET /api/v1/extras": (req) => {
      if (!ver) return proibido();
      const aba = new URL(req.url).searchParams.get("aba") === "pagos" ? "pagos" : "a_pagar";
      const pago = (s: ExtraLinha["situacao"]) => s === "pago" || s === "pago_legado";
      const grupos = new Map<string, GrupoExtras>();
      for (const e of [...bp.extras].sort((x, y) => x.data.localeCompare(y.data))) {
        const l = linha(e);
        if (pago(l.situacao) !== (aba === "pagos")) continue;
        const g = grupos.get(e.beneficiario.id) ?? { beneficiario: e.beneficiario, extras: [], total_centavos: 0 };
        g.extras.push(l);
        g.total_centavos += l.situacao === "a_pagar_holerite" ? 0 : (l.pagamento?.valor_centavos ?? l.valor_sugerido_centavos ?? 0);
        grupos.set(e.beneficiario.id, g);
      }
      return json(200, {
        aba,
        data_sugerida: proximo5ou20(b.hoje),
        grupos: [...grupos.values()].sort((x, y) => x.beneficiario.nome.localeCompare(y.beneficiario.nome, "pt-BR")),
      });
    },
    "POST /api/v1/extras/quitacoes": async (req) => {
      if (!lancar) return proibido();
      const p = (await req.clone().json()) as PedidoQuitacao;
      return idempotente(req, () => {
        const es = p.itens.map((i) => bp.extras.find((e) => e.ocorrencia_id === i.ocorrencia_id));
        if (!es.length || es.some((e) => !e)) return invalido("extra não encontrado");
        const extras = es as ExtraInterno[];
        if (new Set(extras.map((e) => e.beneficiario.id)).size > 1) return invalido("os extras são de beneficiários diferentes", "beneficiarios_diferentes");
        if (new Set(extras.map((e) => e.holerite)).size > 1) return invalido("holerite e por fora não se quitam juntos", "meios_diferentes");
        if (extras.some((e) => situacao(e) !== "a_pagar" && situacao(e) !== "a_pagar_holerite")) return json(409, { erro: "extra_ja_quitado", mensagem: "um dos extras já foi pago" });
        const ben = extras[0]!.beneficiario;
        const l = novo({
          dono: ben.id,
          vinculo_id: extras[0]!.vinculo_id ?? null,
          fornecedor_id: extras[0]!.fornecedor_id ?? null,
          natureza: extras[0]!.holerite ? "extra_holerite" : ben.tipo === "fornecedor" ? "pagamento_contratado" : "extra_por_fora",
          meio: extras[0]!.holerite ? "holerite" : "pix",
          competencia: p.competencia ?? p.data.slice(0, 7),
          data: p.data,
          valor_centavos: extras.reduce((t, e) => t + (e.valor_sugerido_centavos ?? 0), 0),
          observacao: p.observacao ?? null,
          documento_id: p.comprovante ? `doc-${++bp.seq}` : (p.documento_id ?? null),
          ocorrencias: extras.map((e) => e.ocorrencia_id),
        });
        return json(201, vista(l));
      });
    },
    "POST /api/v1/lancamentos": async (req) => {
      if (!lancar) return proibido();
      const d = (await req.clone().json()) as NovoLancamento;
      return idempotente(req, () => {
        if (!(d.valor_centavos > 0)) return invalido("o valor precisa ser maior que zero");
        const dono = donoDoVinculo(d.vinculo_id) ?? d.fornecedor_id;
        if (!dono) return invalido("informe o vínculo ou o fornecedor");
        const l = novo({
          dono,
          vinculo_id: d.vinculo_id ?? null,
          fornecedor_id: d.fornecedor_id ?? null,
          natureza: d.natureza,
          meio: d.meio,
          competencia: d.competencia,
          data: d.data,
          valor_centavos: NEGATIVAS.includes(d.natureza) ? -d.valor_centavos : d.valor_centavos,
          observacao: d.observacao ?? null,
          documento_id: d.comprovante ? `doc-${++bp.seq}` : (d.documento_id ?? null),
          ocorrencias: [],
        });
        return json(201, vista(l));
      });
    },
    "POST /api/v1/lancamentos/:id/estorno": async (req, { id }) => {
      if (!lancar) return proibido();
      const { motivo, data } = (await req.clone().json()) as { motivo: string; data?: string | null };
      return idempotente(req, () => {
        const o = bp.lancamentos.find((l) => l.id === id);
        if (!o) return json(404, { erro: "nao_encontrado", mensagem: "Não encontrado." });
        if (!motivo?.trim()) return invalido("informe o motivo");
        if (o.estorno_de) return invalido("um estorno não pode ser estornado", "estorno_de_estorno");
        if (o.estornado_por) return json(409, { erro: "ja_estornado", mensagem: "o lançamento já foi estornado" });
        const e = novo({ ...o, valor_centavos: -o.valor_centavos, data: data ?? b.hoje, observacao: motivo, documento_id: null });
        e.estorno_de = o.id;
        o.estornado_por = e.id;
        return json(201, vista(e));
      });
    },
    "GET /api/v1/pessoas/:id/extrato": (_req, { id: pessoa }) => {
      if (!ver) return proibido();
      const meus = bp.lancamentos.filter((l) => l.dono === pessoa);
      const comps = [...new Set(meus.map((l) => l.competencia))].sort().reverse();
      return json(200, {
        pessoa_id: pessoa,
        nome: b.pessoas.find((p) => p.id === pessoa)?.nome ?? "",
        competencias: comps.map((c) => {
          const ls = meus.filter((l) => l.competencia === c).sort((x, y) => x.data.localeCompare(y.data) || x.id.localeCompare(y.id));
          return { competencia: c, total_centavos: ls.reduce((t, l) => t + l.valor_centavos, 0), lancamentos: ls.map(vista) };
        }),
      });
    },
    "GET /api/v1/pessoas/:id/extrato/exportar": () => (ver ? json(200, {}) : proibido()),
    "GET /api/v1/parametros/:chave/impacto": (req, { chave }) => {
      if (!ver) return proibido();
      const a_partir_de = new URL(req.url).searchParams.get("a_partir_de") ?? b.hoje;
      const vinculos = b.pessoas.filter((p) => p.vinculos.some((v) => !v.encerramento)).length;
      return json(200, { chave, a_partir_de, vinculos, criterio: "Vínculos abertos na data." });
    },
  };
}
