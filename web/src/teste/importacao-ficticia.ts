// Servidor falso da importação do Sentinela (F2, fatia 1b), no contrato de eb7a709. Só nomes fictícios; a planilha é
// imaginária (nunca a real, ADR 0016). Imita o servidor só no que a tela precisa: nome igual sem acento → reconhecido;
// repetição exata → duplicata ignorada; sem tipo, sem pessoa ou sem vínculo → pendente; chave já importada → igual.
import type { DecisaoDeLinha, DecisaoNome, Importacao, LinhaImportada, NomeImportado, PedidoDecisoes } from "@/api/importacao";
import type { Banco } from "@/teste/pessoas-ficticias";
import type { Rotas } from "@/teste/servidor";

type Bruta = { n: number; aba: string; linha: number; data: string | null; nome: string | null; tipo_legado: string | null; equipe: string | null; pago: boolean | null };
type Lote = {
  id: string;
  sha: string;
  nome_arquivo: string;
  estado: Importacao["estado"];
  versao: number;
  criado_em: string;
  aplicado_em: string | null;
  pago_sem_data: boolean | null;
  brutas: Bruta[];
  nomes: Map<string, DecisaoNome>;
  linhas: Map<number, DecisaoDeLinha>;
};

const INTERNO = "Eventos - Interno";
const EXTERNO = "Eventos - Externo";
/** D7: tipos legados → tipo do ZERIS (pelo nome do tipo). */
const TIPO_DO_LEGADO: Record<string, string> = {
  "atestado plantao": "Atestado",
  "atestado diaria": "Atestado",
  atestado: "Atestado",
  extra: "Extra",
  falta: "Falta",
  "extra externo – cuidador": "Extra",
  "extra da casa – cuidador": "Extra",
};
export const normalizar = (s: string) =>
  s
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase()
    .replace(/\s+/g, " ")
    .trim();
const pad = (n: number) => String(n).padStart(2, "0");

/** Planilha imaginária: ago a out/2026. `versaoNova` acrescenta linhas de novembro (outra versão do arquivo). */
function planilha(versaoNova: boolean): Bruta[] {
  const conhecidos = ["Bruno Exemplo", "Carla Modelo", "Davi Amostra", "Elisa Simulada", "Fábio Imaginário", "Gabriela Sintética"];
  const legados = ["Atestado Plantão", "Falta", "Extra", "Atestado Plantão", "Extra", "Falta", "Atestado", "Atestado Diaria"];
  const brutas: Bruta[] = [];
  const add = (aba: string, data: string | null, nome: string | null, tipo: string | null, extra: Partial<Bruta> = {}) =>
    brutas.push({ n: brutas.length + 1, aba, linha: brutas.filter((l) => l.aba === aba).length + 2, data, nome, tipo_legado: tipo, equipe: null, pago: null, ...extra });
  for (let i = 0; i < 30; i++) add(INTERNO, `2026-${pad(8 + Math.floor(i / 10))}-${pad((i % 10) * 3 + 1)}`, conhecidos[i % conhecidos.length]!, legados[i % legados.length]!);
  add(INTERNO, "2026-09-04", "Alice F.", "Falta");
  add(INTERNO, "2026-09-18", "Alice F.", "Atestado Plantão");
  add(INTERNO, "2026-09-10", "B. Exemplo", "Falta");
  add(INTERNO, "2026-10-12", "B. Exemplo", "Extra");
  add(INTERNO, "2026-08-21", "Teodoro Inexistente", "Falta");
  add(INTERNO, "2026-09-05", "Carla Modelo", "Falta");
  add(INTERNO, "2026-09-05", "Carla Modelo", "Falta");
  add(INTERNO, "2026-08-14", "Elisa Simulada", null);
  add(INTERNO, "2026-10-23", "Fábio Imaginário", null);
  add(INTERNO, "2026-08-11", "Nelson Sintético", "Falta");
  add(INTERNO, null, "Davi Amostra", "Falta");
  for (let i = 0; i < 6; i++)
    add(EXTERNO, `2026-${pad(8 + (i % 3))}-${pad(3 + i * 2)}`, i < 3 ? "Zuleica Avulsa" : "Davi Amostra", i % 2 ? "Extra Externo – Cuidador" : "Extra da Casa – Cuidador", {
      equipe: "PL1D",
      pago: i < 4,
    });
  if (versaoNova) for (let i = 0; i < 3; i++) add(INTERNO, `2026-11-${pad(2 + i * 5)}`, conhecidos[i]!, "Falta");
  return brutas;
}

export function rotasImportacao(b: Banco, opcoes: { quem?: string; papel?: "direcao" | "administrativo" | "consulta"; desfazerAnterior?: Rotas[string] } = {}) {
  const lotes: Lote[] = [];
  const importadas = new Map<string, string>(); // chave natural → id da importação
  let seq = 0;
  const json = (status: number, corpo?: unknown) => ({ status, corpo });
  const recusa = (status: number, erro: string, mensagem: string) => json(status, { erro, mensagem });
  const direcao = (opcoes.papel ?? "direcao") === "direcao";
  const pessoas = () => b.pessoas.map((p) => ({ id: p.id, nome: p.nome }));
  const semVinculoAntesDe = new Map([["Nelson Sintético", "2026-09-01"]]);
  const tipoPorNome = (nome: string) => b.tiposOcorrencia.find((t) => t.nome === nome);
  const chave = (l: Bruta) => `sentinela:${l.aba}:${l.data}:${normalizar(l.nome ?? "")}:${normalizar(l.tipo_legado ?? "")}`;

  function vista(lote: Lote): Importacao {
    const nomesVistos = new Map<string, NomeImportado>();
    for (const l of lote.brutas) {
      if (!l.nome) continue;
      const busca = normalizar(l.nome);
      const n = nomesVistos.get(busca);
      if (n) {
        n.linhas++;
        if (l.data && (!n.primeira_data || l.data < n.primeira_data)) n.primeira_data = l.data;
        continue;
      }
      const iguais = pessoas().filter((p) => normalizar(p.nome) === busca);
      const decisao = lote.nomes.get(busca) ?? null;
      const tokens = busca.split(" ").filter((t) => t.length >= 3);
      nomesVistos.set(busca, {
        nome: l.nome,
        nome_busca: busca,
        linhas: 1,
        primeira_data: l.data,
        situacao: decisao ? "decidido" : iguais.length === 1 ? "reconhecido" : iguais.length > 1 ? "ambiguo" : "sem_correspondencia",
        pessoa: decisao?.acao === "pessoa" ? (pessoas().find((p) => p.id === decisao.pessoa_id) ?? null) : iguais.length === 1 ? iguais[0]! : null,
        decisao,
        sugestoes: iguais.length === 1 ? [] : iguais.length > 1 ? iguais : pessoas().filter((p) => tokens.some((t) => normalizar(p.nome).split(" ").includes(t))),
      });
    }
    const repetidas = new Map<string, number>();
    const linhas: LinhaImportada[] = lote.brutas.map((l) => {
      const dl = lote.linhas.get(l.n);
      const n = l.nome ? nomesVistos.get(normalizar(l.nome)) : undefined;
      const k = chave(l);
      const vez = (repetidas.get(k) ?? 0) + 1;
      repetidas.set(k, vez);
      const ref = vez > 1 ? `${k}#${vez}` : k;
      const duplicata = vez > 1;
      const mapeado = l.tipo_legado ? tipoPorNome(TIPO_DO_LEGADO[normalizar(l.tipo_legado)] ?? "") : undefined;
      const tipo = dl?.tipo_id ? b.tiposOcorrencia.find((t) => t.id === dl.tipo_id) : mapeado;
      const base = {
        ...l,
        nome_busca: n?.nome_busca ?? null,
        tipo_id: tipo?.id ?? null,
        tipo_nome: tipo?.nome ?? null,
        duplicata,
        decisao: dl?.acao ?? null,
        pendencia: null,
        motivo: null,
        ocorrencia_id: null,
      };
      if (!l.data || !l.nome) return { ...base, situacao: "erro", motivo: !l.data ? "Sem data." : "Sem nome." };
      if (lote.estado === "aplicado" && importadas.get(ref) === lote.id) return { ...base, situacao: "importada", ocorrencia_id: `oc-${lote.id}-${l.n}` };
      if (dl?.acao === "ignorar" || n?.decisao?.acao === "ignorar" || (duplicata && dl?.acao !== "importar")) return { ...base, situacao: "ignorada" };
      if (importadas.has(ref)) return { ...base, situacao: "igual" };
      if (!n?.pessoa && n?.decisao?.acao !== "externo") return { ...base, situacao: "pendente", pendencia: n?.situacao === "ambiguo" ? "pessoa_ambigua" : "sem_pessoa" };
      if (!tipo) return { ...base, situacao: "pendente", pendencia: "sem_tipo", motivo: "Evento em branco na planilha." };
      const limite = semVinculoAntesDe.get(l.nome);
      if (limite && l.data < limite) return { ...base, situacao: "pendente", pendencia: "sem_vinculo", motivo: `Sem vínculo em ${l.data.split("-").reverse().join("/")}.` };
      return { ...base, situacao: "nova" };
    });
    const conta = (s: LinhaImportada["situacao"]) => linhas.filter((l) => l.situacao === s).length;
    const pend = (p: NonNullable<LinhaImportada["pendencia"]>) => linhas.filter((l) => l.pendencia === p).length;
    const nomes = [...nomesVistos.values()];
    const porTipo = new Map<string, { tipo_legado: string | null; tipo_nome: string | null; novas: number; iguais: number }>();
    const porComp = new Map<string, number>();
    for (const l of linhas) {
      if (l.situacao !== "nova" && l.situacao !== "igual" && l.situacao !== "importada") continue;
      const k = `${l.tipo_legado}|${l.tipo_nome}`;
      const c = porTipo.get(k) ?? { tipo_legado: l.tipo_legado ?? null, tipo_nome: l.tipo_nome ?? null, novas: 0, iguais: 0 };
      if (l.situacao === "igual") c.iguais++;
      else {
        c.novas++;
        porComp.set(l.data!.slice(0, 7), (porComp.get(l.data!.slice(0, 7)) ?? 0) + 1);
      }
      porTipo.set(k, c);
    }
    const datas = linhas.map((l) => l.data).filter((d): d is string => !!d).sort();
    const pendentes = conta("pendente");
    return {
      id: lote.id,
      arquivo_sha256: lote.sha,
      nome_arquivo: lote.nome_arquivo,
      estado: lote.estado,
      versao: lote.versao,
      criado_em: lote.criado_em,
      criado_por: opcoes.quem ?? "Direção",
      aplicado_em: lote.aplicado_em,
      aplicado_por: lote.aplicado_em ? (opcoes.quem ?? "Direção") : null,
      pago_sem_data: lote.pago_sem_data,
      periodo: datas.length ? { inicio: datas[0]!, fim: datas.at(-1)! } : null,
      abas: [INTERNO, EXTERNO].map((nome) => ({ nome, linhas: lote.brutas.filter((l) => l.aba === nome).length })),
      resumo: {
        total: linhas.length,
        novas: conta("nova"),
        iguais: conta("igual"),
        ignoradas: conta("ignorada"),
        pendentes,
        erros: conta("erro"),
        importadas: conta("importada"),
        pago_sem_data: linhas.filter((l) => l.pago && (l.situacao === "nova" || l.situacao === "importada")).length,
        externos_a_criar: nomes.filter((n) => n.decisao?.acao === "externo").length,
      },
      pendencias: {
        nomes: nomes.filter((n) => (n.situacao === "sem_correspondencia" || n.situacao === "ambiguo") && !n.decisao).length,
        sem_pessoa: pend("sem_pessoa"),
        pessoa_ambigua: pend("pessoa_ambigua"),
        sem_tipo: pend("sem_tipo"),
        sem_vinculo: pend("sem_vinculo"),
      },
      por_tipo: [...porTipo.values()],
      por_competencia: [...porComp].sort().map(([competencia, novas]) => ({ competencia, novas })),
      nomes,
      linhas,
      pode_aplicar: lote.estado === "analisado" && pendentes === 0,
      hipoteses: ["“Pago” = 1 quer dizer extra já pago, sem data conhecida.", "Extras entram sem valor: a planilha não traz valor nem data de pagamento."],
    };
  }

  const achar = (id?: string) => lotes.find((l) => l.id === id);
  const naoAchou = () => recusa(404, "nao_encontrado", "Importação não encontrada.");
  const soDirecao = () => recusa(403, "proibido", "Só a Direção importa do Sentinela.");

  const rotas: Rotas = {
    "GET /api/v1/importacoes": (req) => {
      if (!direcao) return soDirecao();
      const abertos = new URL(req.url).searchParams.get("abertos") === "true";
      return json(
        200,
        lotes
          .filter((l) => !abertos || l.estado === "analisado")
          .map((l) => ({ id: l.id, nome_arquivo: l.nome_arquivo, estado: l.estado, linhas: l.brutas.length, criado_em: l.criado_em, criado_por: opcoes.quem ?? "Direção", aplicado_em: l.aplicado_em })),
      );
    },
    "POST /api/v1/importacoes/sentinela": async (req) => {
      if (!direcao) return soDirecao();
      const bytes = new Uint8Array(await req.arrayBuffer());
      if (bytes[0] !== 0x50 || bytes[1] !== 0x4b) return recusa(422, "planilha_invalida", "O arquivo não é uma planilha XLSX.");
      const sha = `sha-${bytes.length}-${bytes.at(-1)}`;
      const mesmo = lotes.find((l) => l.sha === sha && l.estado !== "cancelado");
      if (mesmo) return json(200, vista(mesmo));
      const l: Lote = {
        id: `imp-${++seq}`,
        sha,
        nome_arquivo: new URL(req.url).searchParams.get("nome") ?? "planilha.xlsx",
        estado: "analisado",
        versao: 1,
        criado_em: "2026-12-12T13:00:00.000Z",
        aplicado_em: null,
        pago_sem_data: null,
        brutas: planilha(bytes.at(-1) !== 1),
        nomes: new Map(),
        linhas: new Map(),
      };
      lotes.push(l);
      return json(201, vista(l));
    },
    "GET /api/v1/importacoes/:id": (_req, { id }) => {
      if (!direcao) return soDirecao();
      const l = achar(id);
      return l ? json(200, vista(l)) : naoAchou();
    },
    "PUT /api/v1/importacoes/:id/decisoes": async (req, { id }) => {
      if (!direcao) return soDirecao();
      const l = achar(id);
      if (!l) return naoAchou();
      const p = (await req.json()) as PedidoDecisoes;
      if (l.estado !== "analisado") return recusa(409, "importacao_encerrada", "Esta importação já foi encerrada.");
      if (p.versao !== l.versao) return recusa(409, "registro_alterado", "A importação mudou desde a sua leitura.");
      for (const d of p.nomes ?? []) {
        if (d.acao === "externo" && (!d.telefone?.trim() || !d.pix_chave?.trim()))
          return recusa(422, "externo_incompleto", "O externo precisa de telefone e chave de pagamento (PIX).");
        if (d.acao === "pessoa" && !b.pessoas.some((x) => x.id === d.pessoa_id)) return recusa(422, "pessoa_inexistente", "Pessoa não encontrada.");
        l.nomes.set(d.nome_busca, d);
      }
      for (const n of p.nomes_desfeitos ?? []) l.nomes.delete(n);
      for (const d of p.linhas ?? []) {
        if (d.acao == null && !d.tipo_id) l.linhas.delete(d.n);
        else l.linhas.set(d.n, d);
      }
      l.versao++;
      return json(200, vista(l));
    },
    "POST /api/v1/importacoes/:id/aplicar": async (req, { id }) => {
      if (!direcao) return soDirecao();
      const l = achar(id);
      if (!l) return naoAchou();
      const p = (await req.json()) as { versao: number; pago_sem_data?: boolean | null };
      if (l.estado !== "analisado") return recusa(409, "importacao_encerrada", "Esta importação já foi encerrada.");
      if (p.versao !== l.versao) return recusa(409, "registro_alterado", "A importação mudou desde a sua leitura.");
      const v = vista(l);
      if (v.resumo.pendentes > 0) return recusa(409, "importacao_pendente", "Ainda há linhas pendentes.");
      if (v.resumo.pago_sem_data > 0 && p.pago_sem_data == null) return recusa(422, "confirmar_pago", "Confirme o que fazer com a coluna Pago.");
      const vezes = new Map<string, number>();
      for (const linha of l.brutas) {
        const k = chave(linha);
        const vez = (vezes.get(k) ?? 0) + 1;
        vezes.set(k, vez);
        if (v.linhas.find((x) => x.n === linha.n)?.situacao === "nova") importadas.set(vez > 1 ? `${k}#${vez}` : k, l.id);
      }
      l.estado = "aplicado";
      l.aplicado_em = "2026-12-12T13:30:00.000Z";
      l.pago_sem_data = p.pago_sem_data ?? null;
      l.versao++;
      return json(200, vista(l));
    },
    "POST /api/v1/importacoes/:id/cancelar": (_req, { id }) => {
      const l = achar(id);
      if (!l) return naoAchou();
      l.estado = "cancelado";
      return json(200, vista(l));
    },
    "GET /api/v1/importacoes/:id/relatorio.csv": (_req, { id }) => {
      const l = achar(id);
      if (!l) return naoAchou();
      return json(200, vista(l).linhas.map((x) => `${x.aba};${x.linha};${x.situacao}`).join("\n"));
    },
    "POST /api/v1/lotes/:id/desfazer": (req, params) => {
      const l = achar(params.id);
      if (!l) return opcoes.desfazerAnterior ? opcoes.desfazerAnterior(req, params) : naoAchou();
      let revertidos = 0;
      for (const [k, dono] of importadas)
        if (dono === l.id) {
          importadas.delete(k);
          revertidos++;
        }
      l.estado = "cancelado";
      return json(200, { lote_id: l.id, revertidos });
    },
  };
  return { rotas, lotes };
}
