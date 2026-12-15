// Falso da F3, fatia 2 (apuração de VA, VT e adiantamento, "Como chegou", previsto × creditado), no contrato gerado.
// A conta é fixa e fictícia: a tela não refaz conta, só mostra. Imita o que a tela precisa ver: calcular e ajustar só a
// Direção, ajuste com motivo e versão (409 `item_alterado`), recalcular mantém o ajuste e marca `base_mudou` quando o
// calculado muda, item que deixou de valer sai com `tinha_ajuste`, idempotência por chave.
import type { NovaConcessao } from "@/api/concessoes";
import type { Esquemas } from "@/api/cliente";
import type { Apuracao, ItemApuracao, LinhaApuracao, MemoriaCalculo, Rubrica } from "@/api/apuracao";
import type { Banco, Manipulador, Resposta } from "@/teste/pessoas-ficticias";

type Papel = "direcao" | "administrativo" | "consulta";

export type BancoApuracao = {
  itens: ItemApuracao[];
  calculado_em: Record<string, string>;
  /** Somado ao calculado no próximo cálculo, por `vinculo:rubrica` (para simular a base que mudou). */
  variacao: Record<string, number>;
  concessoes: Array<Esquemas["Concessao"]>;
  /** Vínculos que deixam de entrar no próximo cálculo. */
  fora: string[];
  /** Créditos do livro por `pessoa:competência:rubrica` (o "creditado" do previsto). */
  creditos: Record<string, number>;
  feitos: Record<string, unknown>;
  seq: number;
};

const json = (status: number, corpo?: unknown): Resposta => ({ status, corpo });
const proibido = () => json(403, { erro: "proibido", mensagem: "sem permissão" });

export function criarBancoApuracao(b: Banco): BancoApuracao {
  const p0 = b.pessoas[0]!;
  return { itens: [], calculado_em: {}, variacao: {}, concessoes: [], fora: [], creditos: { [`${p0.id}:2026-12:va`]: 42_000, [`${p0.id}:2026-12:vt`]: 20_400 }, feitos: {}, seq: 0 };
}

const anterior = (c: string) => {
  const [a, m] = c.split("-").map(Number) as [number, number];
  return m === 1 ? `${a - 1}-12` : `${a}-${String(m - 1).padStart(2, "0")}`;
};

type Conta = { base: number; dif: number; cred: number; dias?: number };

function memoria(comp: string, rubrica: Rubrica, conta: Conta | null, extra: Partial<MemoriaCalculo> = {}): MemoriaCalculo {
  const dia = rubrica === "va" ? 2_000 : 1_020;
  const res = conta ? conta.base + conta.dif - conta.cred : 0;
  return {
    regra: rubrica === "adiantamento" ? "adiantamento_v1" : `${rubrica}_v2`,
    referencia: `${comp}-01`,
    base:
      rubrica === "adiantamento"
        ? null
        : { competencia: comp, regra: "dias_uteis_5x2", dias: conta ? conta.base / dia : 0, datas: [], escala: "expediente_5x2", feriados: [{ data: `${comp}-25`, nome: "Natal" }] },
    base_anterior: null,
    ocorrencias: [],
    lancamentos: [],
    levados: [],
    concessoes: [],
    sem_concessoes: null,
    parametros:
      rubrica === "adiantamento"
        ? [{ chave: "adiantamento_percentual", rotulo: "Adiantamento", valor: 4_000, parametro_id: "pa-adi", desde: "2026-01-01" }]
        : [{ chave: `${rubrica}_dia`, rotulo: rubrica === "va" ? "VA por dia" : "VT por dia", valor: dia, parametro_id: `pa-${rubrica}`, desde: "2026-12-07" }],
    salario: null,
    linhas:
      conta && rubrica !== "adiantamento"
        ? [
            { rotulo: "Base", conta: `R$ ${dia / 100} × ${conta.base / dia} dias (dias_uteis_5x2)`, valor_centavos: conta.base },
            { rotulo: "Diferença do mês anterior", conta: "1 falta", valor_centavos: conta.dif },
            { rotulo: "Já creditado", conta: `${conta.cred ? 1 : 0} lançamento(s)`, valor_centavos: -conta.cred },
            { rotulo: "Resultado", conta: conta.dias != null ? `${conta.dias} dias de VT` : "base + diferença − creditado", valor_centavos: res },
          ]
        : [],
    resultado: conta ? { base_centavos: conta.base, diferenca_centavos: conta.dif, creditado_centavos: conta.cred, resultado_centavos: res, dias: conta.dias ?? null } : null,
    avisos: [],
    ...extra,
  };
}

/** O que o motor fictício calcula para a competência: Alice (5x2, falta em M−1), Bruno (crédito a mais), Carla (admissão). */
function calculo(b: Banco, comp: string): Array<{ vinculo: string; rubrica: Rubrica; valor: number | null; memoria: MemoriaCalculo; pendencias: string[] }> {
  const [alice, bruno, carla] = [b.pessoas[0]!, b.pessoas[1]!, b.pessoas[2]!];
  const va = (v: string) => v;
  const ant = anterior(comp);
  return [
    {
      vinculo: va(alice.vinculos[0]!.id),
      rubrica: "va",
      valor: 42_000,
      memoria: memoria(comp, "va", { base: 44_000, dif: -2_000, cred: 0 }, {
        base_anterior: { competencia: ant, regra: "dias_uteis_5x2", dias: 21, datas: [], escala: "expediente_5x2", feriados: [] },
        ocorrencias: [{ id: "oc-falta-1", tipo: "Falta", efeito_tipo: "falta", inicio: `${ant}-10`, fim: `${ant}-10`, mes: ant, efeito: "desconta", dias: 1, datas: [`${ant}-10`] }],
      }),
      pendencias: [],
    },
    { vinculo: alice.vinculos[0]!.id, rubrica: "vt", valor: 21_420, memoria: memoria(comp, "vt", { base: 22_440, dif: -1_020, cred: 0, dias: 21 }), pendencias: [] },
    {
      vinculo: alice.vinculos[0]!.id,
      rubrica: "adiantamento",
      valor: 80_000,
      memoria: memoria(comp, "adiantamento", null, {
        salario: { valor_centavos: 200_000, origem: "cargo", cargo: "Cuidador" },
        linhas: [{ rotulo: "Adiantamento", conta: "R$ 2.000,00 × 40,00%", valor_centavos: 80_000 }],
      }),
      pendencias: [],
    },
    {
      vinculo: bruno.vinculos[0]!.id,
      rubrica: "va",
      valor: -8_000,
      memoria: memoria(comp, "va", { base: 32_000, dif: 0, cred: 40_000 }, {
        lancamentos: [{ id: "lc-dep-1", natureza: "valor_depositado", meio: "pix", data: `${comp}-02`, competencia: comp, valor_centavos: 40_000, papel: "creditado" }],
      }),
      pendencias: [],
    },
    {
      vinculo: carla.vinculos[0]!.id,
      rubrica: "va",
      valor: null,
      memoria: memoria(comp, "va", null),
      pendencias: [`admissão no mês (10/${comp.slice(5, 7)}/${comp.slice(0, 4)}): revisar`],
    },
  ];
}

export function rotasApuracao(b: Banco, ba: BancoApuracao, papel: Papel): Record<string, Manipulador> {
  const ler = papel !== "consulta";
  const direcao = papel === "direcao";
  const donoDe = (vinculo: string) => b.pessoas.find((p) => p.vinculos.some((v) => v.id === vinculo))!;

  function vista(comp: string): Apuracao {
    const doMes = ba.itens.filter((i) => i.competencia === comp);
    const linhas = new Map<string, LinhaApuracao>();
    for (const i of doMes) {
      const p = donoDe(i.vinculo_id);
      const v = p.vinculos.find((x) => x.id === i.vinculo_id)!;
      const l = linhas.get(i.vinculo_id) ?? { vinculo_id: i.vinculo_id, pessoa_id: p.id, nome: p.nome, matricula: v.matricula ?? null, va: null, vt: null, adiantamento: null };
      l[i.rubrica] = i;
      linhas.set(i.vinculo_id, l);
    }
    const soma = (r: Rubrica) => doMes.filter((i) => i.rubrica === r).reduce((t, i) => t + (i.valor_final ?? 0), 0);
    return {
      competencia: comp,
      calculado_em: ba.calculado_em[comp] ?? null,
      linhas: [...linhas.values()].sort((x, y) => x.nome.localeCompare(y.nome, "pt-BR")),
      totais: { va_centavos: soma("va"), vt_centavos: soma("vt"), adiantamento_centavos: soma("adiantamento"), pendentes: doMes.filter((i) => i.pendencias.length > 0).length },
    };
  }
  const final = (i: Pick<ItemApuracao, "valor_calculado" | "ajuste">) =>
    i.ajuste?.valor_concedido ??
    (i.valor_calculado == null ? (i.ajuste?.valor_centavos ?? null) : i.valor_calculado + (i.ajuste?.valor_centavos ?? 0));

  return {
    "GET /api/v1/apuracoes/:competencia": (_req, { competencia }) => (ler ? json(200, vista(competencia!)) : proibido()),
    "POST /api/v1/apuracoes/:competencia/calcular": (req, { competencia }) => {
      if (!direcao) return proibido();
      const chave = req.headers.get("Idempotency-Key")!;
      if (ba.feitos[chave]) return json(200, ba.feitos[chave]);
      const comp = competencia!;
      const agora = new Date().toISOString();
      const novos = calculo(b, comp).filter((c) => !ba.fora.includes(c.vinculo));
      let nNovos = 0;
      let nAtualizados = 0;
      const baseMudou: string[] = [];
      for (const c of novos) {
        const valor = c.valor == null ? null : c.valor + (ba.variacao[`${c.vinculo}:${c.rubrica}`] ?? 0);
        const atual = ba.itens.find((i) => i.competencia === comp && i.vinculo_id === c.vinculo && i.rubrica === c.rubrica);
        if (!atual) {
          nNovos++;
          ba.itens.push({
            id: `ap-${++ba.seq}`,
            competencia: comp,
            vinculo_id: c.vinculo,
            rubrica: c.rubrica,
            regra: c.memoria.regra,
            valor_calculado: valor,
            ajuste: null,
            valor_final: valor,
            pendencias: c.pendencias,
            base_mudou: false,
            versao: 1,
            memoria: c.memoria,
            calculado_em: agora,
          });
          continue;
        }
        if (atual.valor_calculado !== valor) {
          nAtualizados++;
          if (atual.ajuste) {
            atual.base_mudou = true;
            baseMudou.push(atual.id);
          }
        }
        atual.valor_calculado = valor;
        atual.valor_final = final(atual);
        atual.memoria = { ...c.memoria, concessoes: atual.memoria.concessoes, sem_concessoes: atual.memoria.concessoes.length ? valor : null };
        atual.calculado_em = agora;
        atual.versao++;
      }
      const removidos = ba.itens
        .filter((i) => i.competencia === comp && !novos.some((c) => c.vinculo === i.vinculo_id && c.rubrica === i.rubrica))
        .map((i) => ({ vinculo_id: i.vinculo_id, rubrica: i.rubrica, tinha_ajuste: !!i.ajuste }));
      ba.itens = ba.itens.filter((i) => !(i.competencia === comp && removidos.some((r) => r.vinculo_id === i.vinculo_id && r.rubrica === i.rubrica)));
      ba.calculado_em[comp] = agora;
      const r = { novos: nNovos, atualizados: nAtualizados, base_mudou: baseMudou, removidos, apuracao: vista(comp) };
      ba.feitos[chave] = r;
      return json(200, r);
    },
    "POST /api/v1/apuracoes/itens/:id/ajuste": async (req, { id }) => {
      if (!direcao) return proibido();
      const chave = req.headers.get("Idempotency-Key")!;
      if (ba.feitos[chave]) return json(200, ba.feitos[chave]);
      const p = (await req.clone().json()) as { valor_centavos: number | null; motivo: string | null; versao: number };
      const item = ba.itens.find((i) => i.id === id);
      if (!item) return json(404, { erro: "nao_encontrado", mensagem: "item inexistente" });
      if (item.versao !== p.versao) return json(409, { erro: "item_alterado", mensagem: "o item mudou desde que foi aberto: confira e tente de novo" });
      if (p.valor_centavos != null) {
        if (!p.motivo?.trim()) return json(422, { erro: "motivo_obrigatorio", mensagem: "informe o motivo do ajuste" });
        if (p.valor_centavos === 0 && item.valor_calculado != null) return json(422, { erro: "invalido", mensagem: "um ajuste de zero não muda nada" });
        item.ajuste = { valor_centavos: p.valor_centavos, motivo: p.motivo.trim(), autor: "Direção Fictícia", em: new Date().toISOString() };
      } else item.ajuste = null;
      item.base_mudou = false;
      item.valor_final = final(item);
      item.versao++;
      ba.feitos[chave] = { ...item };
      return json(200, item);
    },
    "GET /api/v1/concessoes": () => (ler ? json(200, ba.concessoes) : proibido()),
    "POST /api/v1/concessoes": async (req) => {
      const n = (await req.clone().json()) as NovaConcessao;
      const em = "2026-12-14T12:00:00.000Z";
      const id = `co-${++ba.seq}`;
      const doItem = (rubrica: Rubrica) => ba.itens.find((i) => i.competencia === n.competencia && i.vinculo_id === n.vinculo_id && i.rubrica === rubrica);
      const aplicar = (item: ItemApuracao, texto: string, novo: number) => {
        item.memoria = {
          ...item.memoria,
          sem_concessoes: item.memoria.sem_concessoes ?? item.valor_calculado ?? null,
          concessoes: [...item.memoria.concessoes, { id, tipo: n.tipo, texto, motivo: n.motivo, por: "Direção Fictícia", em }],
        };
        item.valor_final = novo;
        item.ajustado = true;
        item.versao++;
      };
      if (n.tipo === "valor") {
        const item = doItem(n.rubrica!);
        if (item) {
          item.ajuste = { valor_centavos: n.valor! - (item.valor_calculado ?? 0), motivo: n.motivo, autor: "Direção Fictícia", em, valor_concedido: n.valor! };
          aplicar(item, "Valor final concedido", n.valor!);
        }
      } else if (n.tipo === "dias") {
        for (const [rubrica, dias, dia] of [["va", n.dias_va, 2_000], ["vt", n.dias_vt, 1_020]] as const) {
          const item = dias ? doItem(rubrica) : undefined;
          if (item) aplicar(item, `${dias! > 0 ? "+" : ""}${dias} dia(s) de ${rubrica.toUpperCase()}`, (item.valor_final ?? 0) + dias! * dia);
        }
      }
      const c = { ...n, id, vinculo_id: n.vinculo_id ?? "", pessoa_id: "", nome: "", por: "Direção Fictícia", em };
      ba.concessoes.push(c);
      return json(200, c);
    },
    "POST /api/v1/concessoes/:id/revogar": async (req, { id }) => {
      const { motivo } = (await req.clone().json()) as { motivo: string };
      const c = ba.concessoes.find((x) => x.id === id)!;
      c.revogada_motivo = motivo;
      c.revogada_em = "2026-12-14T12:00:00.000Z";
      for (const item of ba.itens.filter((i) => i.memoria.concessoes.some((x) => x.id === id))) {
        item.memoria = { ...item.memoria, concessoes: item.memoria.concessoes.filter((x) => x.id !== id) };
        item.ajuste = null;
        item.ajustado = false;
        item.valor_final = item.valor_calculado ?? null;
        item.versao++;
      }
      return json(200, c);
    },
    "GET /api/v1/apuracoes/:competencia/exportar": () => (ler ? json(200, {}) : proibido()),
    "GET /api/v1/pessoas/:id/previsto": (_req, { id }) => {
      if (!ler) return proibido();
      const p = b.pessoas.find((x) => x.id === id);
      if (!p) return json(404, { erro: "nao_encontrado", mensagem: "pessoa inexistente" });
      const meus = ba.itens.filter((i) => p.vinculos.some((v) => v.id === i.vinculo_id));
      const comps = [...new Set(meus.map((i) => i.competencia))].sort().reverse();
      return json(200, {
        pessoa_id: p.id,
        competencias: comps.map((c) => ({
          competencia: c,
          itens: meus
            .filter((i) => i.competencia === c)
            .map((i) => {
              const creditado = ba.creditos[`${p.id}:${c}:${i.rubrica}`] ?? 0;
              return {
                rubrica: i.rubrica,
                vinculo_id: i.vinculo_id,
                item_id: i.id,
                previsto_centavos: i.pendencias.length && i.valor_final == null ? null : i.valor_final,
                creditado_centavos: creditado,
                diferenca_centavos: i.valor_final == null ? null : creditado - i.valor_final,
                pendente: i.valor_final == null,
              };
            }),
        })),
      });
    },
  };
}
