// Escala FICTÍCIA (F1, fatia 2): "Agora", escala do dia e feriados, imitando o contrato gerado. A regra é a do domínio
// (crates/zeris-dominio/src/escala.rs): a equipe trabalha no dia D se `(D − âncora) mod 2 = 0`; o noturno pertence ao
// dia de início; o expediente 5x2 é de segunda a sexta, menos os feriados cadastrados.
// Sem o alias `@/`: as prévias empacotam este arquivo com o esbuild.
import type {
  AbrangenciaFeriado,
  Agora,
  AlteracaoFeriado,
  ExpedienteDia,
  Feriado,
  MotivoSaida,
  NovoFeriado,
  PessoaNaEscala,
  Plantao,
  SaidaPlantao,
  SugestaoFeriado,
} from "../api/escala";
import { cadastrosFicha } from "./ficha-ficticia";

type Resposta = { status: number; corpo?: unknown };
type Manipulador = (req: Request, p: Record<string, string>) => Resposta | Promise<Resposta>;
type Papel = "direcao" | "administrativo" | "consulta";
type Linha = { inicio?: string | null; fim?: string | null };

/** O que esta parte precisa do banco falso (estrutural, para não depender de pessoas-ficticias.ts). */
export type BancoEscala = {
  hoje: string;
  seq: number;
  feriados: Feriado[];
  equipes: Array<{
    id: string;
    codigo: string;
    nome?: string | null;
    turno: "D" | "N";
    hora_inicio: string;
    hora_fim: string;
    ativa: boolean;
    ancoras: Array<Linha & { data_ancora: string }>;
    lideres: Array<Linha & { pessoa_id: string; nome: string }>;
  }>;
  pessoas: Array<{
    id: string;
    nome: string;
    apelido?: string | null;
    telefone?: string | null;
    ficha?: { contato: { whatsapp?: string | null; whatsapp_mesmo_telefone?: boolean | null } };
    vinculos: Array<{
      id: string;
      matricula?: number | null;
      inicio?: string | null;
      encerramento?: string | null;
      escala: Array<Linha & { valor: { tipo: string; equipe?: { id: string } | null } }>;
      ficha?: { ocorrencias: Array<{ tipo_id: string; inicio: string; fim: string | null }> };
    }>;
  }>;
};

const TIPOS = cadastrosFicha().tiposOcorrencia;

export function somarDiasEscala(d: string, n: number): string {
  const t = new Date(`${d}T12:00:00Z`);
  t.setUTCDate(t.getUTCDate() + n);
  return t.toISOString().slice(0, 10);
}
const diasEntre = (a: string, b: string) => Math.round((Date.parse(`${b}T12:00:00Z`) - Date.parse(`${a}T12:00:00Z`)) / 86_400_000);
const vigente = <L extends Linha>(lista: L[], d: string) => lista.find((x) => (x.inicio == null || x.inicio <= d) && (x.fim == null || d < x.fim));
const diaDaSemana = (d: string) => new Date(`${d}T12:00:00Z`).getUTCDay();

export function rotasEscala(b: BancoEscala, papel: Papel): Record<string, Manipulador> {
  const json = (status: number, corpo?: unknown): Resposta => ({ status, corpo });
  const proibido = () => json(403, { erro: "proibido", mensagem: "sem permissão" });
  const naoEncontrado = () => json(404, { erro: "nao_encontrado", mensagem: "não encontrado" });
  const invalido = (mensagem: string) => json(422, { erro: "invalido", mensagem });
  const conflito = (erro: string, mensagem: string) => json(409, { erro, mensagem });
  const direcao = papel === "direcao";

  const ativoNoDia = (v: BancoEscala["pessoas"][number]["vinculos"][number], d: string) =>
    !!v.inicio && v.inicio <= d && (v.encerramento == null || d <= v.encerramento);

  // Férias e afastamentos da ficha tiram a pessoa do plantão (ela segue em `membros`, com a saída). A Consulta não vê o
  // motivo de saúde: "Ausência", sem id.
  function ausencia(v: BancoEscala["pessoas"][number]["vinculos"][number], d: string): SaidaPlantao | null {
    const o = v.ficha?.ocorrencias.find((x) => x.inicio <= d && (x.fim == null || d <= x.fim));
    if (!o) return null;
    const t = TIPOS.find((x) => x.id === o.tipo_id);
    if (!t || (t.classe_sensibilidade !== "geral" && papel === "consulta")) return { motivo: "ausencia", rotulo: "Ausência", ocorrencia_id: null };
    return { motivo: t.efeito as MotivoSaida, rotulo: t.nome, ocorrencia_id: null };
  }

  function naEscala(p: BancoEscala["pessoas"][number], v: BancoEscala["pessoas"][number]["vinculos"][number] | null, d: string): PessoaNaEscala {
    const contato = p.ficha?.contato;
    const telefone = p.telefone ?? null;
    return {
      pessoa_id: p.id,
      vinculo_id: v?.id ?? null,
      nome: p.nome,
      apelido: p.apelido ?? null,
      matricula: v?.matricula ?? null,
      telefone,
      whatsapp: contato?.whatsapp_mesmo_telefone ? telefone : papel === "consulta" ? null : (contato?.whatsapp ?? null),
      ...(() => {
        const saida = v ? ausencia(v, d) : null;
        return { ausencia: saida?.rotulo ?? null, saida };
      })(),
      feriado_trabalhado: false,
    };
  }

  const feriadosDoDia = (d: string) => b.feriados.filter((f) => f.data === d);

  function plantao(e: BancoEscala["equipes"][number], dia: string): Plantao | null {
    const p = plantaoBase(e, dia);
    return p && { ...p, efetivo: [...(p.lider ? [p.lider] : []), ...p.membros].filter((m) => !m.saida).length };
  }

  function plantaoBase(e: BancoEscala["equipes"][number], dia: string): Omit<Plantao, "efetivo"> | null {
    const ancora = vigente(e.ancoras, dia)?.data_ancora;
    if (!e.ativa || !ancora || ((diasEntre(ancora, dia) % 2) + 2) % 2 !== 0) return null;
    const noturno = e.hora_fim <= e.hora_inicio;
    const lider = vigente(e.lideres, dia);
    const doTime = b.pessoas.flatMap((p) =>
      p.vinculos.filter((v) => ativoNoDia(v, dia) && vigente(v.escala, dia)?.valor.equipe?.id === e.id).map((v) => ({ p, v })),
    );
    const pLider = lider && b.pessoas.find((p) => p.id === lider.pessoa_id);
    return {
      equipe: { id: e.id, codigo: e.codigo, nome: e.nome ?? null, turno: e.turno },
      dia,
      inicio: `${dia}T${e.hora_inicio}`,
      fim: `${noturno ? somarDiasEscala(dia, 1) : dia}T${e.hora_fim}`,
      hora_inicio: e.hora_inicio,
      hora_fim: e.hora_fim,
      paridade: Number(dia.slice(8)) % 2 === 0 ? "par" : "impar",
      ancora,
      feriado: feriadosDoDia(dia).find((f) => f.tipo === "feriado")?.nome ?? null,
      facultativo: feriadosDoDia(dia).find((f) => f.tipo === "facultativo")?.nome ?? null,
      lider: pLider ? naEscala(pLider, doTime.find((x) => x.p.id === pLider.id)?.v ?? null, dia) : null,
      membros: doTime
        .filter((x) => x.p.id !== lider?.pessoa_id)
        .map((x) => naEscala(x.p, x.v, dia))
        .sort((x, y) => x.nome.localeCompare(y.nome, "pt-BR")),
      entradas: [],
    };
  }

  const plantoesDoDia = (dia: string) =>
    b.equipes
      .map((e) => plantao(e, dia))
      .filter((x): x is Plantao => !!x)
      .sort((x, y) => x.inicio.localeCompare(y.inicio) || x.equipe.codigo.localeCompare(y.equipe.codigo));

  function expediente(dia: string): ExpedienteDia {
    const feriados = feriadosDoDia(dia);
    const util = ![0, 6].includes(diaDaSemana(dia)) && !feriados.some((f) => f.tipo === "feriado");
    const membros = util
      ? b.pessoas
          .flatMap((p) => p.vinculos.filter((v) => ativoNoDia(v, dia) && vigente(v.escala, dia)?.valor.tipo === "expediente_5x2").map((v) => naEscala(p, v, dia)))
          .sort((x, y) => x.nome.localeCompare(y.nome, "pt-BR"))
      : [];
    return { dia, dia_util: util, feriados, membros, entradas: [] };
  }

  function agora(em: string): Agora {
    const dia = em.slice(0, 10);
    const candidatos = [-1, 0, 1, 2].flatMap((n) => plantoesDoDia(somarDiasEscala(dia, n)));
    const emCurso = candidatos.filter((p) => p.inicio <= em && em < p.fim);
    const futuros = candidatos.filter((p) => p.inicio > em);
    const proximo = futuros[0]?.inicio;
    return { em, fuso: "America/Sao_Paulo", em_curso: emCurso, a_seguir: futuros.filter((p) => p.inicio === proximo), expediente: expediente(dia), extras_sem_plantao: [] };
  }

  const dataValida = (d: string | null | undefined) => !!d && /^\d{4}-\d{2}-\d{2}$/.test(d) && !Number.isNaN(Date.parse(d));
  const ABRANGENCIAS: AbrangenciaFeriado[] = ["nacional", "estadual", "municipal"];

  return {
    "GET /api/v1/agora": (req) => {
      const em = new URL(req.url).searchParams.get("em") ?? `${b.hoje}T12:00`;
      if (!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}$/.test(em)) return invalido("instante inválido (use AAAA-MM-DDTHH:MM)");
      return json(200, agora(em));
    },
    "GET /api/v1/escala/:dia": (_req, { dia }) => {
      if (!dataValida(dia)) return invalido("data inválida");
      return json(200, { dia, plantoes: plantoesDoDia(dia!), expediente: expediente(dia!), extras_sem_plantao: [] });
    },
    "GET /api/v1/feriados": (req) => {
      const ano = new URL(req.url).searchParams.get("ano");
      const lista = b.feriados.filter((f) => !ano || f.data.startsWith(`${ano}-`)).sort((x, y) => x.data.localeCompare(y.data));
      return json(200, lista);
    },
    "GET /api/v1/feriados/sugestoes": (req) => {
      const ano = Number(new URL(req.url).searchParams.get("ano"));
      if (!(ano >= 2000 && ano <= 2999)) return invalido("ano fora do intervalo");
      // Sugestões FICTÍCIAS: nomes e normas inventados, só para exercitar a tela.
      const s = (md: string, nome: string, fonte: string): SugestaoFeriado => {
        const data = `${ano}-${md}`;
        return { data, nome, abrangencia: "nacional", fonte, cadastrado: b.feriados.some((f) => f.data === data) };
      };
      return json(200, [s("01-01", "Feriado de exemplo A", "Norma fictícia nº 1"), s("05-01", "Feriado de exemplo B", "Norma fictícia nº 2"), s("11-15", "Feriado de exemplo C", "Norma fictícia nº 3")]);
    },
    "POST /api/v1/feriados": async (req) => {
      if (!direcao) return proibido();
      const n = (await req.json()) as NovoFeriado;
      if (!dataValida(n.data)) return invalido("data inválida");
      if (!n.nome?.trim()) return invalido("informe o nome do feriado");
      if (!ABRANGENCIAS.includes(n.abrangencia)) return invalido("abrangência inválida");
      if (b.feriados.some((f) => f.data === n.data)) return conflito("feriado_existente", "já há um feriado nesta data");
      const f: Feriado = {
        id: `fe-${++b.seq}`,
        data: n.data,
        nome: n.nome.trim(),
        abrangencia: n.abrangencia,
        tipo: n.tipo ?? "feriado",
        ...(n.fonte ? { fonte: n.fonte } : {}),
        ...(n.uf ? { uf: n.uf } : {}),
        ...(n.municipio_ibge ? { municipio_ibge: n.municipio_ibge } : {}),
        versao: 1,
      };
      b.feriados.push(f);
      return json(201, f);
    },
    "PATCH /api/v1/feriados/:id": async (req, { id }) => {
      if (!direcao) return proibido();
      const f = b.feriados.find((x) => x.id === id);
      if (!f) return naoEncontrado();
      const a = (await req.json()) as AlteracaoFeriado;
      if (a.versao !== f.versao) return conflito("registro_alterado", "o feriado mudou desde que você abriu");
      if (a.data != null && !dataValida(a.data)) return invalido("data inválida");
      if (a.nome != null && !a.nome.trim()) return invalido("informe o nome do feriado");
      if (a.data != null && b.feriados.some((x) => x.id !== f.id && x.data === a.data)) return conflito("feriado_existente", "já há um feriado nesta data");
      Object.assign(f, {
        ...(a.data != null ? { data: a.data } : {}),
        ...(a.nome != null ? { nome: a.nome.trim() } : {}),
        ...(a.abrangencia != null ? { abrangencia: a.abrangencia } : {}),
        ...(a.tipo != null ? { tipo: a.tipo } : {}),
        ...(a.fonte != null ? { fonte: a.fonte || null } : {}),
        ...(a.uf != null ? { uf: a.uf || null } : {}),
        ...(a.municipio_ibge != null ? { municipio_ibge: a.municipio_ibge || null } : {}),
        versao: f.versao + 1,
      });
      return json(200, f);
    },
    "DELETE /api/v1/feriados/:id": (_req, { id }) => {
      if (!direcao) return proibido();
      const i = b.feriados.findIndex((x) => x.id === id);
      if (i < 0) return naoEncontrado();
      b.feriados.splice(i, 1);
      return { status: 204 };
    },
  };
}
