// Falso da F3, fatia 3 (fechamento), sobre o contrato gerado. Imita o que a tela precisa ver: só a Direção age; aprovar
// recusa com bloqueio; "ciente"; enviado com data; a deriva com assinatura (409 se mudou); retificar (motivo) gera a
// v+1 e, se já enviada, a compensação; levar resolve os itens com valor; compensação lançada ou dispensada.
import type { Compensacao, Fechamento, ItemDeriva } from "@/api/fechamento";
import type { Banco, Manipulador, Resposta } from "@/teste/pessoas-ficticias";

type Papel = "direcao" | "administrativo" | "consulta";

export type BancoFechamento = {
  fechamentos: Record<string, Fechamento>;
  derivas: Record<string, ItemDeriva[]>;
  /** Quem teve só a folha do mês mudada, por competência. */
  folha: Record<string, string[]>;
  compensacoes: Compensacao[];
  seq: number;
};

const json = (status: number, corpo?: unknown): Resposta => ({ status, corpo });
const proibido = () => json(403, { erro: "proibido", mensagem: "sem permissão" });

export function criarBancoFechamento(): BancoFechamento {
  return { fechamentos: {}, derivas: {}, folha: {}, compensacoes: [], seq: 0 };
}

export function novoFechamento(comp: string, m: Partial<Fechamento> = {}): Fechamento {
  return {
    competencia: comp,
    estado: "rascunho",
    versao: null,
    bloqueios: [],
    pendencias: [],
    admissao_a_confirmar: [],
    totais: { va_centavos: 34_000, vt_centavos: 21_420, adiantamento_centavos: 80_000, pendentes: 0 },
    itens: 3,
    deriva: null,
    folha_mudou: [],
    ajustados: 0,
    compensacoes_abertas: 0,
    versoes: [],
    ...m,
  };
}

/** O fechamento da competência; o primeiro acesso cria o rascunho com pendências fictícias. */
function obter(b: Banco, bf: BancoFechamento, comp: string): Fechamento {
  const [bruno, carla] = [b.pessoas[1]!, b.pessoas[2]!];
  const f = (bf.fechamentos[comp] ??= novoFechamento(comp, {
    pendencias: [
      { chave: "pf-1", tipo: "pendencia", vinculo_id: carla.vinculos[0]!.id, pessoa_id: carla.id, nome: carla.nome, rubrica: "va", texto: "admissão no mês: revisar" },
      { chave: "pf-2", tipo: "negativo", vinculo_id: bruno.vinculos[0]!.id, pessoa_id: bruno.id, nome: bruno.nome, rubrica: "va", texto: "resultado negativo" },
    ],
  }));
  const itens = bf.derivas[comp] ?? [];
  f.deriva =
    f.estado !== "rascunho" && itens.length
      ? { itens: itens.length, total_centavos: itens.reduce((t, i) => t + i.diferenca_centavos, 0), padrao: f.estado === "enviado" ? "levar" : "retificar" }
      : null;
  f.folha_mudou = f.estado !== "rascunho" ? (bf.folha[comp] ?? []) : [];
  f.compensacoes_abertas = bf.compensacoes.filter((c) => c.competencia === comp && c.estado === "aberta").length;
  return f;
}

export function rotasFechamento(b: Banco, bf: BancoFechamento, papel: Papel): Record<string, Manipulador> {
  const ler = papel !== "consulta";
  const direcao = papel === "direcao";
  const corpo = async (req: Request) => (await req.clone().json().catch(() => ({}))) as Record<string, unknown>;
  const assinatura = (comp: string) => `sig-${(bf.derivas[comp] ?? []).length}`;
  const diff = (comp: string) => {
    const f = obter(b, bf, comp);
    const itens = bf.derivas[comp] ?? [];
    return {
      competencia: comp,
      folha_mudou: bf.folha[comp] ?? [],
      estado: f.estado,
      versao: f.versao,
      padrao: f.deriva?.padrao ?? null,
      assinatura: assinatura(comp),
      total_centavos: itens.reduce((t, i) => t + i.diferenca_centavos, 0),
      itens,
    };
  };
  const conferir = (comp: string, a: unknown) =>
    a !== assinatura(comp) ? json(409, { erro: "deriva_mudou", mensagem: "os valores mudaram: confira de novo" }) : null;

  return {
    "GET /api/v1/fechamentos/:competencia": (_r, { competencia }) => (ler ? json(200, obter(b, bf, competencia!)) : proibido()),
    "POST /api/v1/fechamentos/:competencia/aprovar": (_r, { competencia }) => {
      if (!direcao) return proibido();
      const f = obter(b, bf, competencia!);
      if (f.bloqueios.length) return json(422, { erro: "aprovacao_bloqueada", mensagem: "há bloqueios para aprovar" });
      Object.assign(f, { estado: "aprovado", versao: 1, aprovado_em: new Date().toISOString(), aprovado_por: "Direção Fictícia" });
      return json(200, f);
    },
    "POST /api/v1/fechamentos/:competencia/ciente": async (req, { competencia }) => {
      if (!direcao) return proibido();
      const f = obter(b, bf, competencia!);
      const d = await corpo(req);
      const p = f.pendencias.find((x) => x.chave === d.chave);
      if (!p) return json(422, { erro: "pendencia_inexistente", mensagem: "esta pendência não existe mais" });
      p.ciente = d.ciente ? { autor: "Direção Fictícia", em: new Date().toISOString() } : null;
      if (d.ciente) f.bloqueios = f.bloqueios.filter((x) => x.chave !== p.chave);
      return json(200, f);
    },
    "POST /api/v1/fechamentos/:competencia/enviado": async (req, { competencia }) => {
      if (!direcao) return proibido();
      const f = obter(b, bf, competencia!);
      if (f.estado === "rascunho") return json(409, { erro: "competencia_em_rascunho", mensagem: "aprove antes de marcar como enviada" });
      Object.assign(f, { estado: "enviado", enviado_data: (await corpo(req)).data as string });
      return json(200, f);
    },
    "GET /api/v1/fechamentos/:competencia/deriva": (_r, { competencia }) => (ler ? json(200, diff(competencia!)) : proibido()),
    "POST /api/v1/fechamentos/:competencia/retificar": async (req, { competencia }) => {
      if (!direcao) return proibido();
      const f = obter(b, bf, competencia!);
      const d = await corpo(req);
      if (!String(d.motivo ?? "").trim()) return json(422, { erro: "motivo_obrigatorio", mensagem: "informe o motivo da retificação" });
      const erro = conferir(competencia!, d.assinatura);
      if (erro) return erro;
      const versao = (f.versao ?? 1) + 1;
      if (f.estado === "enviado") {
        bf.compensacoes.push(
          ...(bf.derivas[competencia!] ?? []).map((i) => ({
            id: `cp-${++bf.seq}`,
            competencia: competencia!,
            versao,
            vinculo_id: i.vinculo_id,
            pessoa_id: i.pessoa_id,
            nome: i.nome,
            rubrica: i.rubrica,
            previsto_centavos: i.depois_centavos ?? 0,
            anterior_centavos: i.antes_centavos ?? 0,
            valor_centavos: (i.depois_centavos ?? 0) - (i.antes_centavos ?? 0),
            estado: "aberta" as const,
            criado_em: new Date().toISOString(),
          })),
        );
      }
      bf.derivas[competencia!] = [];
      bf.folha[competencia!] = [];
      f.versao = versao;
      return json(200, obter(b, bf, competencia!));
    },
    "POST /api/v1/fechamentos/:competencia/levar": async (req, { competencia }) => {
      if (!direcao) return proibido();
      const erro = conferir(competencia!, (await corpo(req)).assinatura);
      if (erro) return erro;
      const resto = (bf.derivas[competencia!] ?? []).filter((i) => i.situacao === "pendente");
      if (resto.length === (bf.derivas[competencia!] ?? []).length) return json(422, { erro: "deriva_sem_valor", mensagem: "sem valor para levar" });
      bf.derivas[competencia!] = resto;
      return json(200, diff(competencia!));
    },
    "GET /api/v1/compensacoes": (req) => {
      if (!ler) return proibido();
      const q = new URL(req.url).searchParams;
      return json(
        200,
        bf.compensacoes.filter((c) => (!q.get("estado") || c.estado === q.get("estado")) && (!q.get("pessoa_id") || c.pessoa_id === q.get("pessoa_id"))),
      );
    },
    "POST /api/v1/compensacoes/:id/lancar": async (req, { id }) => {
      if (!direcao) return proibido();
      const c = bf.compensacoes.find((x) => x.id === id);
      if (!c) return json(404, { erro: "nao_encontrado", mensagem: "compensação inexistente" });
      if (c.estado !== "aberta") return json(409, { erro: "compensacao_resolvida", mensagem: "já resolvida" });
      const d = await corpo(req);
      c.estado = "lancada";
      c.lancamento = { id: `lc-cp-${++bf.seq}`, competencia: d.competencia as string, data: d.data as string, meio: d.meio as string };
      return json(200, c);
    },
    "POST /api/v1/compensacoes/:id/dispensar": async (req, { id }) => {
      if (!direcao) return proibido();
      const c = bf.compensacoes.find((x) => x.id === id);
      if (!c) return json(404, { erro: "nao_encontrado", mensagem: "compensação inexistente" });
      const motivo = String((await corpo(req)).motivo ?? "").trim();
      if (!motivo) return json(422, { erro: "motivo_obrigatorio", mensagem: "informe o motivo" });
      Object.assign(c, { estado: "dispensada", motivo, resolvida_por: "Direção Fictícia", resolvida_em: new Date().toISOString() });
      return json(200, c);
    },
  };
}
