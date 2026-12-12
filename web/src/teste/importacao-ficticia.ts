// Servidor falso da importação do Sentinela (F2, fatia 1b), no formato provisório de `api/importacao.ts`. Só nomes
// fictícios; a planilha é imaginária (nunca a real, ADR 0016). As regras de casamento e de "igual" são do servidor: aqui
// só há um roteiro fixo, para a interface ter o que mostrar.
import type { Decisao, DecisaoPago, Decisoes, Lote, Previa } from "@/api/importacao";
import type { Rotas } from "@/teste/servidor";

type LinhaFicticia = { aba: string; linha: number; data: string; nome: string; legado: string; tipo_nome: string | null; ja_existe: boolean };
type LoteInterno = Lote & { sha256: string; linhasPlanilha: LinhaFicticia[]; decisoes: Decisoes };

const INTERNO = "Eventos - Interno";
const EXTERNO = "Eventos - Externo";
const TIPO_DO_LEGADO: Record<string, string | null> = {
  "Atestado Plantão": "Atestado",
  "Atestado Diaria": "Atestado",
  Atestado: "Atestado",
  Extra: "Extra",
  Falta: "Falta",
  "Extra Externo – Cuidador": "Extra",
  "Extra da Casa – Cuidador": "Extra",
  "": null,
};

/** Planilha imaginária: ago a out/2026, aba Interno e aba Externo. */
function planilha(jaAplicada: boolean): LinhaFicticia[] {
  const conhecidos = ["Bruno Exemplo", "Carla Modelo", "Davi Amostra", "Elisa Simulada", "Fábio Imaginário", "Gabriela Sintética"];
  const legados = ["Atestado Plantão", "Falta", "Extra", "Atestado Plantão", "Extra", "Falta", "Atestado", "Atestado Diaria"];
  const linhas: LinhaFicticia[] = [];
  const add = (aba: string, data: string, nome: string, legado: string, ja = false) =>
    linhas.push({ aba, linha: linhas.filter((l) => l.aba === aba).length + 2, data, nome, legado, tipo_nome: TIPO_DO_LEGADO[legado] ?? null, ja_existe: jaAplicada || ja });
  for (let i = 0; i < 36; i++) {
    const mes = 8 + Math.floor(i / 12);
    const dia = String((i % 12) * 2 + 1).padStart(2, "0");
    add(INTERNO, `2026-${String(mes).padStart(2, "0")}-${dia}`, conhecidos[i % conhecidos.length]!, legados[i % legados.length]!, i < 4);
  }
  // Nomes que não casam de primeira, duplicatas exatas e linhas sem tipo.
  add(INTERNO, "2026-09-04", "Alice Ficticia", "Falta");
  add(INTERNO, "2026-09-18", "Alice Ficticia", "Atestado Plantão");
  add(INTERNO, "2026-10-02", "Alice Ficticia", "Extra");
  add(INTERNO, "2026-09-10", "B. Exemplo", "Falta");
  add(INTERNO, "2026-10-12", "B. Exemplo", "Extra");
  add(INTERNO, "2026-08-21", "Teodoro Inexistente", "Falta");
  add(INTERNO, "2026-09-05", "Carla Modelo", "Falta");
  add(INTERNO, "2026-09-05", "Carla Modelo", "Falta");
  add(INTERNO, "2026-10-09", "Davi Amostra", "Extra");
  add(INTERNO, "2026-10-09", "Davi Amostra", "Extra");
  add(INTERNO, "2026-08-14", "Elisa Simulada", "");
  add(INTERNO, "2026-10-23", "Fábio Imaginário", "");
  for (let i = 0; i < 9; i++) add(EXTERNO, `2026-${String(8 + (i % 3)).padStart(2, "0")}-${String(3 + i * 2).padStart(2, "0")}`, i < 4 ? "Zuleica Avulsa" : "Caio Imaginário", i % 3 ? "Extra Externo – Cuidador" : "Extra da Casa – Cuidador");
  return linhas;
}

function decisoesIniciais(linhas: LinhaFicticia[]): Decisoes {
  const conta = (nome: string) => linhas.filter((l) => l.nome === nome);
  const nome = (n: string, candidatos: Decisoes["nomes"][number]["candidatos"]) => ({
    chave: `nome:${n}`,
    nome: n,
    abas: [...new Set(conta(n).map((l) => l.aba))],
    linhas: conta(n).length,
    candidatos,
    decisao: null,
  });
  const dup = (data: string, n: string, evento: string) => ({
    chave: `dup:${data}:${n}:${evento}`,
    data,
    nome: n,
    evento,
    aba: INTERNO,
    linhas: linhas.filter((l) => l.data === data && l.nome === n && l.legado === evento).map((l) => l.linha),
    decisao: null,
  });
  return {
    nomes: [
      nome("Alice Ficticia", [{ pessoa_id: "p-01", nome: "Alice Fictícia", confianca: 96, situacao: "ativo", externo: false }]),
      nome("B. Exemplo", [
        { pessoa_id: "p-02", nome: "Bruno Exemplo", confianca: 72, situacao: "ativo", externo: false },
        { pessoa_id: "p-16", nome: "Paulo Exemplo", confianca: 58, situacao: "ativo", externo: false },
      ]),
      nome("Teodoro Inexistente", []),
      nome("Zuleica Avulsa", []),
    ],
    duplicatas: [dup("2026-09-05", "Carla Modelo", "Falta"), dup("2026-10-09", "Davi Amostra", "Extra")],
    sem_tipo: linhas.filter((l) => !l.legado).map((l) => ({ chave: `semtipo:${l.aba}:${l.linha}`, aba: l.aba, linha: l.linha, data: l.data, nome: l.nome, decisao: null })),
  };
}

function pendencias(d: Decisoes) {
  return { nomes: d.nomes.filter((x) => !x.decisao).length, duplicatas: d.duplicatas.filter((x) => !x.decisao).length, sem_tipo: d.sem_tipo.filter((x) => !x.decisao).length };
}

function previa(l: LoteInterno, tipos: { id: string; nome: string }[]): Previa {
  const por = new Map<string, { novos: number; iguais: number; ignorados: number }>();
  const comp = new Map<string, number>();
  const ignoradosNome = new Set(l.decisoes.nomes.filter((n) => n.decisao?.tipo === "ignorar").map((n) => n.nome));
  for (const linha of l.linhasPlanilha) {
    const st = l.decisoes.sem_tipo.find((s) => s.aba === linha.aba && s.linha === linha.linha);
    const tipo = linha.tipo_nome ?? (st?.decisao?.tipo === "tipo" ? (tipos.find((t) => t.id === (st.decisao as { tipo_id: string }).tipo_id)?.nome ?? "?") : "Sem tipo");
    const c = por.get(tipo) ?? { novos: 0, iguais: 0, ignorados: 0 };
    const dup = l.decisoes.duplicatas.find((g) => g.linhas.includes(linha.linha) && linha.aba === g.aba);
    const repetida = dup?.decisao === "manter_uma" && dup.linhas[0] !== linha.linha;
    if (ignoradosNome.has(linha.nome) || st?.decisao?.tipo === "ignorar" || repetida) c.ignorados++;
    else if (linha.ja_existe) c.iguais++;
    else {
      c.novos++;
      comp.set(linha.data.slice(0, 7), (comp.get(linha.data.slice(0, 7)) ?? 0) + 1);
    }
    por.set(tipo, c);
  }
  const por_tipo = [...por].map(([tipo_nome, c]) => ({ tipo_nome, ...c })).sort((a, b) => a.tipo_nome.localeCompare(b.tipo_nome, "pt-BR"));
  const soma = (k: "novos" | "iguais" | "ignorados") => por_tipo.reduce((s, x) => s + x[k], 0);
  return {
    por_tipo,
    total: { novos: soma("novos"), iguais: soma("iguais"), ignorados: soma("ignorados") },
    por_competencia: [...comp].sort().map(([competencia, novos]) => ({ competencia, novos })),
  };
}

export function rotasImportacao(opcoes: { tipos: { id: string; nome: string }[]; quem?: string; podeEditar?: boolean }) {
  const lotes: LoteInterno[] = [];
  let seq = 0;
  const json = (status: number, corpo?: unknown) => ({ status, corpo });
  const proibido = () => json(403, { erro: "proibido", mensagem: "Você não tem permissão para importar." });
  const publico = (l: LoteInterno): Lote => {
    const { sha256: _s, linhasPlanilha: _l, decisoes: _d, ...resto } = l;
    return { ...resto, pendencias: pendencias(l.decisoes) };
  };
  const achar = (id?: string) => lotes.find((l) => l.id === id);

  const rotas: Rotas = {
    "GET /api/v1/importacoes": () =>
      json(
        200,
        lotes
          .filter((l) => l.estado !== "aplicado" && l.estado !== "cancelado")
          .map((l) => {
            const p = pendencias(l.decisoes);
            return { id: l.id, arquivo_nome: l.arquivo_nome, enviado_em: l.enviado_em, enviado_por: l.enviado_por, estado: l.estado, pendencias: p.nomes + p.duplicatas + p.sem_tipo };
          }),
      ),
    "POST /api/v1/importacoes/sentinela": async (req) => {
      if (opcoes.podeEditar === false) return proibido();
      const { sha256, nome_original } = (await req.json()) as { sha256: string; nome_original: string };
      const mesmo = lotes.find((l) => l.sha256 === sha256 && l.estado !== "cancelado");
      if (mesmo) return json(200, { ...publico(mesmo), reaberto: true });
      const jaAplicada = lotes.some((l) => l.estado === "aplicado");
      const linhas = planilha(jaAplicada);
      const legados = [...new Set(linhas.map((l) => l.legado))];
      const l: LoteInterno = {
        id: `lote-${++seq}`,
        sha256,
        estado: "em_decisao",
        arquivo_nome: nome_original,
        enviado_em: "2026-12-12T13:00:00.000Z",
        enviado_por: opcoes.quem ?? "Direção",
        reaberto: false,
        abas: [INTERNO, EXTERNO].map((nome) => ({ nome, linhas: linhas.filter((x) => x.aba === nome).length })),
        periodo: { inicio: "2026-08-01", fim: "2026-10-31" },
        tipos: legados.map((legado) => {
          const nome = TIPO_DO_LEGADO[legado] ?? null;
          return { legado, tipo_nome: nome, tipo_id: opcoes.tipos.find((t) => t.nome === nome)?.id ?? null, linhas: linhas.filter((x) => x.legado === legado).length };
        }),
        ignoradas_check: 3,
        pendencias: { nomes: 0, duplicatas: 0, sem_tipo: 0 },
        pago: { linhas: 5, decisao: null },
        linhasPlanilha: linhas,
        decisoes: jaAplicada ? { nomes: [], duplicatas: [], sem_tipo: [] } : decisoesIniciais(linhas),
        relatorio: null,
      };
      lotes.push(l);
      return json(201, publico(l));
    },
    "GET /api/v1/importacoes/:id": (_req, { id }) => {
      const l = achar(id);
      return l ? json(200, publico(l)) : json(404, { erro: "nao_encontrado", mensagem: "Importação não encontrada." });
    },
    "GET /api/v1/importacoes/:id/decisoes": (_req, { id }) => {
      const l = achar(id);
      return l ? json(200, l.decisoes) : json(404, { erro: "nao_encontrado", mensagem: "Importação não encontrada." });
    },
    "PUT /api/v1/importacoes/:id/decisoes/:chave": async (req, { id, chave }) => {
      if (opcoes.podeEditar === false) return proibido();
      const l = achar(id);
      if (!l) return json(404, { erro: "nao_encontrado", mensagem: "Importação não encontrada." });
      if (l.estado === "aplicado") return json(409, { erro: "lote_aplicado", mensagem: "Esta importação já foi aplicada." });
      const { decisao } = (await req.json()) as { decisao: Decisao };
      const item = [...l.decisoes.nomes, ...l.decisoes.duplicatas, ...l.decisoes.sem_tipo].find((x) => x.chave === decodeURIComponent(chave!));
      if (!item) return json(404, { erro: "nao_encontrado", mensagem: "Decisão não encontrada." });
      (item as { decisao: Decisao }).decisao = decisao;
      return json(204);
    },
    "PUT /api/v1/importacoes/:id/pago": async (req, { id }) => {
      const l = achar(id);
      if (!l) return json(404, { erro: "nao_encontrado", mensagem: "Importação não encontrada." });
      l.pago.decisao = ((await req.json()) as { decisao: DecisaoPago }).decisao;
      return json(200, publico(l));
    },
    "GET /api/v1/importacoes/:id/previa": (_req, { id }) => {
      const l = achar(id);
      if (!l) return json(404, { erro: "nao_encontrado", mensagem: "Importação não encontrada." });
      const p = pendencias(l.decisoes);
      if (p.nomes + p.duplicatas + p.sem_tipo > 0) return json(409, { erro: "decisoes_pendentes", mensagem: "Ainda há decisões pendentes." });
      return json(200, l.relatorio ?? previa(l, opcoes.tipos));
    },
    "POST /api/v1/importacoes/:id/aplicar": (_req, { id }) => {
      if (opcoes.podeEditar === false) return proibido();
      const l = achar(id);
      if (!l) return json(404, { erro: "nao_encontrado", mensagem: "Importação não encontrada." });
      if (l.relatorio) return json(200, l.relatorio);
      if (l.pago.linhas > 0 && !l.pago.decisao) return json(409, { erro: "pago_pendente", mensagem: "Confirme o que fazer com a coluna Pago." });
      const p = previa(l, opcoes.tipos);
      l.relatorio = { ...p, aplicado_em: "2026-12-12T13:30:00.000Z", aplicado_por: opcoes.quem ?? "Direção" };
      l.estado = "aplicado";
      return json(200, l.relatorio);
    },
    "POST /api/v1/importacoes/:id/cancelar": (_req, { id }) => {
      const l = achar(id);
      if (!l) return json(404, { erro: "nao_encontrado", mensagem: "Importação não encontrada." });
      l.estado = "cancelado";
      return json(204);
    },
  };
  return { rotas, lotes };
}
