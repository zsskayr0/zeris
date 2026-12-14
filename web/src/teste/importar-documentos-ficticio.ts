// Falso da F4, fatia 1 (fila por pasta, lote com desfazer, importações e cruzamento), sobre o contrato.
// Só arquivos e pessoas fictícios.
import type { AtestadoSolto, Importacao, ItemSugestao, OcorrenciaSolta } from "@/api/importarDocumentos";
import type { DocumentoVista } from "@/api/documentos";
import { pronto, type Resposta, usuario } from "@/teste/servidor";

const json = (status: number, corpo?: unknown): Resposta => ({ status, corpo });
const ALICE = { id: "p-1", nome: "Alice Fictícia" };
const BRUNO = { id: "p-2", nome: "Bruno Exemplo" };

function doc(id: string, pasta: string, nome: string): DocumentoVista {
  return {
    id,
    titulo: nome,
    categoria_id: "c-outros",
    categoria_nome: "Outros",
    classe_sensibilidade: "geral",
    criado_em: "2026-12-01T12:00:00.000Z",
    duplicata_de: [],
    duplicata_mantida: false,
    estado: "a_classificar",
    grupo_origem: pasta,
    caminho_origem: `${pasta}/${nome}`,
    origem: "importacao_drive",
    ligacoes: [],
    paginas: [],
    pdf_derivado: "nao_se_aplica",
    selo_backup: { protegido: false, protegido_em: null, texto: "" },
    vencido: false,
    versao: 1,
    versoes: [{ n: 1, mime: "application/pdf", nome_original: nome, derivado: false }],
  } as unknown as DocumentoVista;
}

export function criarBancoImportados() {
  return {
    fila: [doc("d-1", "Alice", "atestado março.pdf"), doc("d-2", "Alice", "contrato.pdf"), doc("d-3", "Diversos", "foto.jpg")],
    desfeitos: [] as string[],
    aceitos: [] as Array<{ id: string; versao: number }>,
    ligados: [] as Array<{ documento: string; ocorrencia: string }>,
    ocorrencias: [] as Array<Record<string, unknown>>,
    semData: false,
  };
}
export type BancoImportados = ReturnType<typeof criarBancoImportados>;

export function rotasImportados(b: BancoImportados, papel: "direcao" | "consulta" = "direcao") {
  let ultimoLote: string[] = [];
  const guardados = new Map<string, DocumentoVista>();
  const previa: ItemSugestao[] = [
    { id: "d-1", versao: 1, titulo: "atestado março.pdf", caminho: "Alice/atestado março.pdf", pessoa_id: ALICE.id, pessoa_nome: ALICE.nome, categoria_id: "c-atestado", categoria_nome: "Atestado", fica: "ativo" },
    { id: "d-2", versao: 1, titulo: "contrato.pdf", caminho: "Alice/contrato.pdf", pessoa_id: ALICE.id, pessoa_nome: ALICE.nome, categoria_id: null, categoria_nome: null, fica: "a_classificar", aviso: "a categoria Contrato exige validade: classifique este sozinho" },
  ];
  const importacoes: Importacao[] = [
    {
      id: "i-1",
      criado_em: "2026-12-01T12:00:00.000Z",
      criado_por: "Direção Fictícia",
      pasta: "Drive fictício",
      novos: 5,
      ja_existiam: 2,
      a_classificar: 3,
      classificados: 2,
      descartados: 0,
      ignorados: [{ caminho: "Alice/planilha.xlsx", motivo: "tipo não aceito" }],
      por_pessoa: [
        { pessoa: ALICE.nome, quantidade: 2 },
        { pessoa: null, quantidade: 1 },
      ],
    },
  ];
  let atestados: AtestadoSolto[] = [{ documento_id: "d-9", titulo: "Atestado fictício", data: "2026-11-05", pessoa_id: ALICE.id, nome: ALICE.nome }];
  let ocorrencias: OcorrenciaSolta[] = [{ ocorrencia_id: "o-9", tipo_nome: "Atestado", vinculo_id: "v-2", inicio: "2026-11-12", fim: "2026-11-13", pessoa_id: BRUNO.id, nome: BRUNO.nome, documentos_proximos: [] }];
  const corpo = async (r: Request) => (await r.clone().json().catch(() => ({}))) as Record<string, unknown>;
  const retirar = (ids: string[]) => {
    ultimoLote = ids;
    for (const id of ids) {
      const d = b.fila.find((x) => x.id === id);
      if (d) guardados.set(id, d);
    }
    b.fila = b.fila.filter((d) => !ids.includes(d.id));
    return ids.map((id) => ({ id, ok: true, estado: "ativo", lote_id: "lt-1" }));
  };

  return {
    "GET /health/ready": pronto,
    "GET /api/v1/eu": () => json(200, { ...usuario(papel), foto: null }),
    "GET /api/v1/sistema/protecao": () => json(200, { situacao: "em_dia", protegido_ate: null }),
    "GET /api/v1/documentos/a-classificar": (r: Request) => {
      const limite = Number(new URL(r.url).searchParams.get("limite") ?? "200");
      return json(200, { total: b.fila.length, itens: b.fila.slice(0, limite), proximo_cursor: null });
    },
    "GET /api/v1/documentos/:id/sugestoes": () => json(200, { pessoas: [], categoria: null, data: { data: null }, ocorrencias: [] }),
    "GET /api/v1/documento-categorias": () =>
      json(200, [
        { id: "c-atestado", nome: "Atestado", ativa: true, exige_validade: false },
        { id: "c-contrato", nome: "Contrato", ativa: true, exige_validade: false },
      ]),
    "GET /api/v1/ocorrencia-tipos": () => json(200, [{ id: "t-atestado", nome: "Atestado", ativo: true, efeito: "atestado" }]),
    "GET /api/v1/pessoas": () => json(200, [ALICE, BRUNO].map((p) => ({ ...p, agendadas: [] }))),
    "GET /api/v1/escala/:dia": (_r: Request, { dia }: Record<string, string>) => json(200, { dia, plantoes: [], expediente: { dia, dia_util: true, feriados: [], membros: [] } }),
    "GET /api/v1/documentos/a-classificar/sugestoes-da-pasta": (r: Request) => {
      const grupo = new URL(r.url).searchParams.get("grupo")!;
      const ids = b.fila.filter((d) => d.grupo_origem === grupo).map((d) => d.id);
      const itens = previa.filter((p) => ids.includes(p.id));
      return json(200, { grupo, itens, sem_sugestao: ids.length - itens.length, truncado: false });
    },
    "POST /api/v1/documentos/a-classificar/aceitar-sugestoes": async (r: Request) => {
      const { itens } = (await corpo(r)) as { itens: typeof b.aceitos };
      b.aceitos.push(...itens);
      return json(200, retirar(itens.map((i) => i.id)));
    },
    "POST /api/v1/documentos/a-classificar/aplicar": async (r: Request) => json(200, retirar((await corpo(r)).ids as string[])),
    "POST /api/v1/documentos/lotes/:id/desfazer": (_r: Request, { id }: Record<string, string>) => {
      b.desfeitos.push(id!);
      b.fila.push(...ultimoLote.map((i) => guardados.get(i)!));
      return json(200, { revertidos: ultimoLote.length });
    },
    "GET /api/v1/documentos/importacoes": () => json(200, importacoes),
    "GET /api/v1/documentos/cruzamento": (r: Request) => {
      const lado = new URL(r.url).searchParams.get("lado");
      return json(200, {
        total_documentos: atestados.length,
        total_ocorrencias: ocorrencias.length,
        proximo_cursor: null,
        documentos: lado === "ocorrencias" ? [] : atestados,
        ocorrencias: lado === "documentos" ? [] : ocorrencias,
      });
    },
    "GET /api/v1/documentos/:id": (_r: Request, { id }: Record<string, string>) =>
      json(200, { ...doc(id!, "Alice", "atestado.pdf"), estado: "ativo", data_referencia: b.semData ? null : "2026-11-05" }),
    "GET /api/v1/documentos": () => json(200, { total: 1, itens: [{ ...doc("d-8", "Bruno", "atestado bruno.pdf"), estado: "ativo", categoria_nome: "Atestado" }], proximo_cursor: null }),
    "POST /api/v1/ocorrencias": async (r: Request) => {
      b.ocorrencias.push(await corpo(r));
      return json(201, { id: "o-novo" });
    },
    "POST /api/v1/documentos/:id/ligacoes": async (r: Request, { id }: Record<string, string>) => {
      const { alvo_id: ocorrencia_id } = (await corpo(r)) as { alvo_id: string };
      b.ligados.push({ documento: id!, ocorrencia: ocorrencia_id });
      atestados = atestados.filter((a) => a.documento_id !== id);
      ocorrencias = ocorrencias.filter((o) => o.ocorrencia_id !== ocorrencia_id);
      return json(200, {});
    },
  };
}
