// Servidor falso da importação de ocorrências (D51). Um arquivo imaginário e fixo; imita o servidor só no que a tela
// precisa: cada decisão tira a sua pendência, e a prévia é recalculada a cada leitura. Só nomes fictícios.
import type { Importacao, LinhaImportada, PedidoDecisoes } from "@/api/importacao";
import type { Banco } from "@/teste/pessoas-ficticias";
import type { Rotas } from "@/teste/servidor";

export function rotasImportacao(banco: Banco, { papel = "direcao" as "direcao" | "administrativo" } = {}) {
  const alice = banco.pessoas[0]!;
  const pedidos: PedidoDecisoes[] = [];
  const aplicados: unknown[] = [];
  let enviado: string | null = null;
  let estado: Importacao["estado"] = "analisado";
  let versao = 1;
  let pessoa: "pessoa" | "ignorar" | null = null;
  let tipo: string | null = null;
  let fornecedor: string | null = null;
  let extrasPagos = { marcado: true, ate: null as string | null };
  const porLinha = new Map<number, { acao?: string | null; modalidade?: LinhaImportada["modalidade"] }>();

  function linhas(): LinhaImportada[] {
    const base = (n: number, l: Partial<LinhaImportada>): LinhaImportada => ({
      n,
      linha: n + 1,
      pessoa_texto: alice.nome,
      tipo_texto: "Falta",
      tipo_nome: "Falta",
      inicio: `2026-10-0${n}`,
      repetida: false,
      situacao: "nova",
      ...l,
    });
    const pendente = (pendencia: LinhaImportada["pendencia"], motivo: string): Partial<LinhaImportada> => ({ situacao: "pendente", pendencia: pendencia!, motivo });
    const repetida = porLinha.get(6)?.acao === "importar";
    return [
      base(1, {}),
      base(2, {
        pessoa_texto: "A. Exemplo",
        ...(pessoa === null ? pendente("sem_pessoa", "pessoa não encontrada") : pessoa === "ignorar" ? { situacao: "ignorada", motivo: "pessoa ignorada" } : {}),
      }),
      base(3, { tipo_texto: "Plantão avulso", tipo_nome: tipo ? "Falta" : null, ...(tipo ? {} : pendente("sem_tipo", "tipo desconhecido")) }),
      base(4, {
        pessoa_texto: null,
        fornecedor_texto: "Cuidados Exemplo",
        tipo_texto: "Extra",
        tipo_nome: "Extra",
        modalidade: "terceirizado",
        ...(fornecedor ? {} : pendente("sem_fornecedor", "fornecedor não cadastrado")),
      }),
      base(5, {
        tipo_texto: "Extra",
        tipo_nome: "Extra",
        modalidade: porLinha.get(5)?.modalidade ?? null,
        ...(porLinha.get(5)?.modalidade ? {} : pendente("sem_modalidade", "modalidade do extra não reconhecida: escolha")),
      }),
      base(6, { inicio: "2026-10-01", repetida: true, decisao: repetida ? "importar" : null, ...(repetida ? {} : { situacao: "ignorada", motivo: "repetida de outra linha do arquivo" }) }),
      base(7, { inicio: "2001-01-01", situacao: "ignorada", pendencia: "sem_vinculo", motivo: `${alice.nome} sem vínculo nesta data: não entra` }),
    ];
  }

  function vista(): Importacao {
    const todas = linhas();
    if (estado === "aplicado") for (const l of todas) if (l.situacao === "nova") l.situacao = "importada";
    const conta = (s: LinhaImportada["situacao"]) => todas.filter((l) => l.situacao === s).length;
    const pende = (p: LinhaImportada["pendencia"]) => todas.filter((l) => l.pendencia === p && l.situacao === "pendente").length;
    const tipos = new Map<string, number>();
    for (const l of todas) if (l.situacao === "nova") tipos.set(l.tipo_nome!, (tipos.get(l.tipo_nome!) ?? 0) + 1);
    const pagos = extrasPagos.marcado ? 2 : 0;
    return {
      id: "imp-1",
      nome_arquivo: enviado,
      arquivo_sha256: "sha-ficticio",
      estado,
      versao,
      criado_em: "2026-12-12T13:00:00.000Z",
      criado_por: "Direção Fictícia",
      avisos: ["Coluna desconhecida ignorada: Setor.", "1 linha(s) em data sem vínculo (ex.: antes da admissão) não entram."],
      periodo: { inicio: "2001-01-01", fim: "2026-10-07" },
      linhas: todas,
      pessoas: [
        {
          chave: "a. exemplo",
          texto: "A. Exemplo",
          linhas: 1,
          situacao: pessoa ? "decidida" : "sem_correspondencia",
          sugestoes: [{ id: alice.id, nome: alice.nome }],
          decisao: pessoa ? { chave: "a. exemplo", acao: pessoa } : null,
          pessoa: pessoa === "pessoa" ? { id: alice.id, nome: alice.nome } : null,
        },
      ],
      tipos: [
        { chave: "falta", texto: "Falta", linhas: 3, decidido: false, tipo_id: "t-falta", tipo_nome: "Falta" },
        { chave: "plantao avulso", texto: "Plantão avulso", linhas: 1, decidido: !!tipo, tipo_id: tipo, tipo_nome: tipo ? "Falta" : null },
      ],
      fornecedores: [{ chave: "cuidados exemplo", texto: "Cuidados Exemplo", linhas: 1, decidido: !!fornecedor, fornecedor_id: fornecedor, fornecedor_nome: fornecedor ? "Cuidados Fictícios Ltda." : null }],
      extras: { marcado: extrasPagos.marcado, padrao: "2026-11", pagos_ate: extrasPagos.ate ?? "2026-11", pagos, a_pagar: 2 - pagos },
      pendencias: {
        pessoas: pende("sem_pessoa"),
        tipos: pende("sem_tipo"),
        fornecedores: pende("sem_fornecedor"),
        sem_modalidade: pende("sem_modalidade"),
        sem_fornecedor: pende("sem_fornecedor"),
        sem_pessoa: pende("sem_pessoa"),
        sem_tipo: pende("sem_tipo"),
        pessoa_ambigua: 0,
        sem_vinculo: 1,
      },
      resumo: {
        total: todas.length,
        novas: conta("nova"),
        iguais: conta("igual"),
        ignoradas: conta("ignorada"),
        pendentes: conta("pendente"),
        erros: conta("erro"),
        importadas: conta("importada"),
      },
      por_tipo: [...tipos].map(([tipo_nome, novas]) => ({ tipo_nome, novas, iguais: 0 })),
      por_competencia: [{ competencia: "2026-10", novas: conta("nova") }],
      pode_aplicar: estado === "analisado" && conta("pendente") === 0,
    };
  }

  const ok = () => ({ status: 200, corpo: vista() });
  const soDirecao = () => ({ status: 403, corpo: { erro: "proibido", mensagem: "Só a Direção importa ocorrências." } });
  const rotas: Rotas = {
    "GET /api/v1/importacoes": () =>
      papel !== "direcao"
        ? soDirecao()
        : { status: 200, corpo: enviado && estado === "analisado" ? [{ id: "imp-1", nome_arquivo: enviado, estado, linhas: 7, criado_em: "2026-12-12T13:00:00.000Z", criado_por: "Direção Fictícia" }] : [] },
    "POST /api/v1/importacoes/ocorrencias": (req) => {
      const reaberta = enviado !== null;
      enviado = new URL(req.url).searchParams.get("nome");
      return { status: reaberta ? 200 : 201, corpo: vista() };
    },
    "GET /api/v1/importacoes/:id": ok,
    "PUT /api/v1/importacoes/:id/decisoes": async (req) => {
      const p = (await req.json()) as PedidoDecisoes;
      if (p.versao !== versao) return { status: 409, corpo: { erro: "registro_alterado", mensagem: "A importação mudou desde a sua leitura." } };
      pedidos.push(p);
      for (const d of p.pessoas ?? []) pessoa = d.acao;
      for (const d of p.tipos ?? []) tipo = d.tipo_id;
      for (const d of p.fornecedores ?? []) fornecedor = d.fornecedor_id;
      for (const d of p.linhas ?? []) porLinha.set(d.n, d);
      if (p.extras_pagos) extrasPagos = { marcado: p.extras_pagos.marcado, ate: p.extras_pagos.ate ?? null };
      versao++;
      return ok();
    },
    "POST /api/v1/importacoes/:id/aplicar": async (req) => {
      aplicados.push(await req.json());
      estado = "aplicado";
      versao++;
      return ok();
    },
    "POST /api/v1/lotes/:id/desfazer": () => {
      estado = "cancelado";
      return { status: 200, corpo: { revertidos: 1 } };
    },
  };
  return { rotas, pedidos, aplicados };
}
