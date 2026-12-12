// Escala com exceções, calendário e trocas FICTÍCIOS (F2, fatia 2), no contrato gerado. A escala-base vem do falso da F1
// (`rotasEscala`); as exceções, das ocorrências do falso da F2 e das trocas gravadas aqui. Imita o servidor só no que a
// tela precisa: ausência deixa a pessoa em `membros` com `saida`; extra entra no plantão de quem ele cobre (sem "cobre",
// vai para `extras_sem_plantao`); troca faz as duas coisas. A mesma regra serve Agora, /escala/{dia} e o calendário.
// Só nomes fictícios.
import type { AvisoTroca, CalendarioMes, DiaCalendario, PedidoTroca, PernaTroca, PreviaTroca } from "@/api/calendario";
import type { Agora, EntradaPlantao, EscalaDia, ExpedienteDia, MotivoSaida, PessoaNaEscala, Plantao, SaidaPlantao } from "@/api/escala";
import { rotasEscala, somarDiasEscala } from "@/teste/escala-ficticia";
import type { BancoOcorrencias } from "@/teste/ocorrencias-ficticias";
import type { Banco } from "@/teste/pessoas-ficticias";
import type { Rotas } from "@/teste/servidor";

type Papel = "direcao" | "administrativo" | "consulta";
// A troca grava um lote (como as ocorrências): desfazer o lote no falso de ocorrências desfaz a troca.
type Perna = { dia: string; equipe_id: string | null; cedente: string; substituto: string; id: string; lote: string };

const dataBr = (d: string) => `${d.slice(8, 10)}/${d.slice(5, 7)}/${d.slice(0, 4)}`;
const diasDoMes = (mes: string) => {
  const n = new Date(Date.UTC(Number(mes.slice(0, 4)), Number(mes.slice(5, 7)), 0)).getUTCDate();
  return Array.from({ length: n }, (_, i) => `${mes}-${String(i + 1).padStart(2, "0")}`);
};
const SAI: Partial<Record<string, MotivoSaida>> = { falta: "falta", atestado: "atestado", afastamento: "afastamento", ferias: "ferias", suspensao: "suspensao" };

export function rotasCalendario(b: Banco, bo: BancoOcorrencias, papel: Papel) {
  const todas: Perna[] = [];
  const vivas = () => todas.filter((n) => bo.lotes.has(n.lote));
  let seq = 0;
  const base = rotasEscala(b, papel);
  const json = (status: number, corpo?: unknown) => ({ status, corpo });
  const recusa = (status: number, erro: string, mensagem: string) => json(status, { erro, mensagem });
  const pessoa = (id: string) => b.pessoas.find((p) => p.id === id);
  const nome = (id: string) => pessoa(id)?.nome ?? "?";
  const ref = (id: string) => ({ pessoa_id: id, nome: nome(id) });
  const tipo = (id: string) => b.tiposOcorrencia.find((t) => t.id === id);
  const ativas = () => bo.ocorrencias.filter((o) => !o.excluida && tipo(o.dados.tipo_id) && o.dados.inicio);
  const cobreDia = (o: (typeof bo.ocorrencias)[number], dia: string) => o.dados.inicio <= dia && dia <= (o.dados.fim ?? o.dados.inicio);
  const escalaBase = (dia: string) => (base["GET /api/v1/escala/:dia"]!(new Request(`http://x/api/v1/escala/${dia}`), { dia }) as { corpo: EscalaDia }).corpo;

  function saida(id: string, dia: string): SaidaPlantao | null {
    const troca = vivas().find((n) => n.cedente === id && n.dia === dia);
    if (troca) return { motivo: "troca", rotulo: `Troca com ${nome(troca.substituto)}`, ocorrencia_id: troca.id, ate: null };
    const o = ativas().find((x) => x.pessoa_id === id && cobreDia(x, dia) && SAI[tipo(x.dados.tipo_id)!.efeito]);
    if (!o) return null;
    const t = tipo(o.dados.tipo_id)!;
    if (papel === "consulta" && t.classe_sensibilidade !== "geral") return { motivo: "ausencia", rotulo: "Ausência", ocorrencia_id: null, ate: o.dados.fim ?? null };
    return { motivo: SAI[t.efeito]!, rotulo: t.nome, ocorrencia_id: o.id, ate: o.dados.fim ?? null };
  }

  const comSaida = (m: PessoaNaEscala, dia: string): PessoaNaEscala => {
    const s = m.saida ?? saida(m.pessoa_id, dia);
    return { ...m, saida: s, ausencia: s?.rotulo ?? null };
  };
  const naEscala = (id: string): PessoaNaEscala => ({ pessoa_id: id, nome: nome(id), feriado_trabalhado: false, apelido: pessoa(id)?.apelido ?? null });
  const extras = (dia: string) => ativas().filter((o) => ["extra", "extra_externo"].includes(tipo(o.dados.tipo_id)!.efeito) && cobreDia(o, dia));
  const entradaExtra = (o: (typeof bo.ocorrencias)[number], coberta?: string | null): EntradaPlantao => ({
    motivo: "extra",
    ocorrencia_id: o.id,
    pessoa: o.pessoa_id ? naEscala(o.pessoa_id) : null,
    fornecedor: o.pessoa_id ? null : "Terceirizado",
    no_lugar_de: coberta ? ref(coberta) : null,
  });
  const cobertoDe = (o: (typeof bo.ocorrencias)[number]) =>
    o.dados.cobre_ocorrencia_id ? (bo.ocorrencias.find((c) => c.id === o.dados.cobre_ocorrencia_id)?.pessoa_id ?? null) : null;

  function aplicar(p: Plantao): Plantao {
    const lider = p.lider ? comSaida(p.lider, p.dia) : null;
    const membros = p.membros.map((m) => comSaida(m, p.dia));
    const grupo = [...(lider ? [lider] : []), ...membros];
    const entradas: EntradaPlantao[] = [
      ...extras(p.dia)
        .filter((o) => grupo.some((m) => m.pessoa_id === cobertoDe(o)))
        .map((o) => entradaExtra(o, cobertoDe(o))),
      ...vivas()
        .filter((n) => n.dia === p.dia && n.equipe_id === p.equipe.id)
        .map((n): EntradaPlantao => ({ motivo: "troca", ocorrencia_id: `${n.id}-b`, pessoa: naEscala(n.substituto), fornecedor: null, no_lugar_de: ref(n.cedente) })),
    ];
    return { ...p, lider, membros, entradas, efetivo: grupo.filter((m) => !m.saida).length + entradas.length };
  }
  const aplicarExpediente = (e: ExpedienteDia): ExpedienteDia => ({ ...e, membros: e.membros.map((m) => comSaida(m, e.dia)) });
  const semPlantao = (dia: string) => extras(dia).filter((o) => !cobertoDe(o)).map((o) => entradaExtra(o));

  function escalaDia(dia: string): EscalaDia {
    const e = escalaBase(dia);
    return { ...e, plantoes: e.plantoes.map(aplicar), expediente: aplicarExpediente(e.expediente), extras_sem_plantao: semPlantao(dia) };
  }

  function calendario(competencia: string, equipe: string | null, pessoaId: string | null): CalendarioMes {
    return {
      competencia,
      dias: diasDoMes(competencia).map((dia): DiaCalendario => {
        const e = escalaDia(dia);
        let plantoes = equipe ? e.plantoes.filter((p) => p.equipe.id === equipe) : e.plantoes;
        let dp: DiaCalendario["pessoa"] = null;
        if (pessoaId) {
          const meu = (p: Plantao) => [p.lider, ...p.membros].some((m) => m?.pessoa_id === pessoaId) || p.entradas.some((n) => n.pessoa?.pessoa_id === pessoaId);
          plantoes = plantoes.filter(meu);
          const m = plantoes.flatMap((p) => [p.lider, ...p.membros]).find((x) => x?.pessoa_id === pessoaId);
          const entrada = plantoes.flatMap((p) => p.entradas).find((n) => n.pessoa?.pessoa_id === pessoaId);
          const s = m?.saida ?? saida(pessoaId, dia);
          dp = {
            escalada: !!m,
            trabalha: (!!m && !s) || !!entrada,
            equipe_codigo: plantoes[0]?.equipe.codigo ?? null,
            saida: s,
            entrada: entrada?.motivo ?? null,
            feriado_trabalhado: false,
          };
        }
        return { dia, feriados: e.expediente.feriados, plantoes, expediente: equipe ? null : e.expediente, extras_sem_plantao: e.extras_sem_plantao, pessoa: dp };
      }),
    };
  }

  function montarTroca(p: PedidoTroca): PreviaTroca | { status: number; erro: string; mensagem: string } {
    const plantaoDe = (id: string, dia: string) => escalaBase(dia).plantoes.find((x) => [x.lider, ...x.membros].some((m) => m?.pessoa_id === id));
    if (!pessoa(p.pessoa_a) || !pessoa(p.pessoa_b) || p.pessoa_a === p.pessoa_b) return { status: 422, erro: "invalido", mensagem: "Escolha duas pessoas diferentes." };
    if (pessoa(p.pessoa_b)!.vinculos.every((v) => v.tipo === "externo_extra"))
      return { status: 422, erro: "sem_vinculo", mensagem: `${nome(p.pessoa_b)} não tem vínculo de funcionário em ${dataBr(p.dia_x)}` };
    const pedidos: Array<[string, string, string]> = [[p.pessoa_a, p.pessoa_b, p.dia_x], ...(p.dia_y ? [[p.pessoa_b, p.pessoa_a, p.dia_y] as [string, string, string]] : [])];
    const lista: PernaTroca[] = [];
    const avisos: AvisoTroca[] = [];
    for (const [i, [cedente, substituto, dia]] of pedidos.entries()) {
      const x = plantaoDe(cedente, dia);
      if (!x) return { status: 422, erro: "fora_da_escala", mensagem: `${nome(cedente)} não está escalada em ${dataBr(dia)}` };
      if (vivas().some((n) => n.cedente === cedente && n.dia === dia))
        return { status: 409, erro: "troca_existente", mensagem: `${nome(cedente)} já cedeu o dia ${dataBr(dia)}` };
      lista.push({ cedente: ref(cedente), substituto: ref(substituto), dia, tipo: "plantao", equipe: x.equipe, inicio: x.inicio, fim: x.fim });
      for (const n of [-1, 0, 1]) {
        const outro = plantaoDe(substituto, somarDiasEscala(dia, n));
        if (!outro) continue;
        if (outro.inicio < x.fim && x.inicio < outro.fim)
          avisos.push({ codigo: "ja_trabalha", mensagem: `${nome(substituto)} já trabalha no plantão ${outro.equipe.codigo} de ${dataBr(outro.dia)}`, perna: i });
        else if (outro.fim === x.inicio || outro.inicio === x.fim)
          avisos.push({ codigo: "plantoes_seguidos", mensagem: `${nome(substituto)} fica com dois plantões seguidos (${outro.equipe.codigo} e ${x.equipe.codigo})`, perna: i });
      }
    }
    return { pernas: lista, avisos };
  }

  async function pedido(req: Request) {
    if (papel === "consulta") return { recusa: recusa(403, "proibido", "A Consulta só vê a escala.") };
    const t = montarTroca((await req.json()) as PedidoTroca);
    return "erro" in t ? { recusa: recusa(t.status, t.erro, t.mensagem) } : { previa: t };
  }

  const rotas: Rotas = {
    "GET /api/v1/agora": async (req) => {
      const r = (await base["GET /api/v1/agora"]!(req, {})) as { status: number; corpo: Agora };
      if (r.status !== 200) return r;
      const a = r.corpo;
      const dia = a.em.slice(0, 10);
      return json(200, { ...a, em_curso: a.em_curso.map(aplicar), a_seguir: a.a_seguir.map(aplicar), expediente: aplicarExpediente(a.expediente), extras_sem_plantao: semPlantao(dia) });
    },
    "GET /api/v1/escala/:dia": (req, params) => {
      const r = base["GET /api/v1/escala/:dia"]!(req, params) as { status: number };
      return r.status === 200 ? json(200, escalaDia(params.dia!)) : r;
    },
    "GET /api/v1/escala/calendario": (req) => {
      const q = new URL(req.url).searchParams;
      const c = q.get("competencia") ?? "";
      if (!/^\d{4}-\d{2}$/.test(c)) return recusa(422, "invalido", "competência inválida (use AAAA-MM)");
      return json(200, calendario(c, q.get("equipe_id"), q.get("pessoa_id")));
    },
    "POST /api/v1/escala/trocas/previa": async (req) => {
      const r = await pedido(req);
      return r.recusa ?? json(200, r.previa);
    },
    "POST /api/v1/escala/trocas": async (req) => {
      const r = await pedido(req);
      if (r.recusa) return r.recusa;
      const lote = `lt-tr-${++seq}`;
      const ids = r.previa!.pernas.map((n, i) => {
        const id = `${lote}-${i + 1}`;
        todas.push({ dia: n.dia, equipe_id: n.equipe?.id ?? null, cedente: n.cedente.pessoa_id, substituto: n.substituto.pessoa_id, id, lote });
        return id;
      });
      bo.lotes.set(lote, ids);
      return json(201, { ids, lote_id: lote, previa: r.previa });
    },
  };
  return { rotas, pernas: vivas };
}
