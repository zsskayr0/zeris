// Calendário da escala e trocas FICTÍCIOS (F2, fatia 2), no formato provisório de `api/calendario.ts`. A escala-base vem
// do falso da F1 (`rotasEscala`); as exceções, das ocorrências do falso da F2 e das trocas gravadas aqui. Imita o
// servidor só no que a tela precisa: ausência tira do plantão, extra põe (no plantão de quem ele cobre), troca faz as
// duas coisas. Só nomes fictícios.
import type { CalendarioEscala, EquipeCalendario, EquipeRef, Entrada, MotivoSaida, PedidoTroca, PernaTroca, PlantaoCalendario, Saida, TrocaVista } from "@/api/calendario";
import type { EscalaDia } from "@/api/escala";
import { rotasEscala } from "@/teste/escala-ficticia";
import type { BancoOcorrencias } from "@/teste/ocorrencias-ficticias";
import type { Banco } from "@/teste/pessoas-ficticias";
import type { Rotas } from "@/teste/servidor";

type Papel = "direcao" | "administrativo" | "consulta";
type Troca = { id: string; pernas: PernaTroca[] };

const ddmm = (d: string) => `${d.slice(8, 10)}/${d.slice(5, 7)}`;
const diasDoMes = (mes: string) => {
  const n = new Date(Date.UTC(Number(mes.slice(0, 4)), Number(mes.slice(5, 7)), 0)).getUTCDate();
  return Array.from({ length: n }, (_, i) => `${mes}-${String(i + 1).padStart(2, "0")}`);
};
const MOTIVOS: Partial<Record<string, MotivoSaida>> = { falta: "falta", atestado: "atestado", afastamento: "afastamento", ferias: "ferias" };

export function rotasCalendario(b: Banco, bo: BancoOcorrencias, papel: Papel) {
  const trocas: Troca[] = [];
  let seq = 0;
  const escala = rotasEscala(b, papel)["GET /api/v1/escala/:dia"]!;
  const json = (status: number, corpo?: unknown) => ({ status, corpo });
  const recusa = (status: number, erro: string, mensagem: string) => json(status, { erro, mensagem });
  const pessoa = (id: string) => b.pessoas.find((p) => p.id === id);
  const externo = (id: string) => !!pessoa(id)?.vinculos.some((v) => v.tipo === "externo_extra");
  const nome = (id: string | null) => (id ? (pessoa(id)?.nome ?? "?") : "Terceirizado");
  const tipo = (id: string) => b.tiposOcorrencia.find((t) => t.id === id);

  function plantoesDoDia(dia: string) {
    const r = escala(new Request(`http://x/api/v1/escala/${dia}`), { dia }) as { corpo: EscalaDia };
    return r.corpo.plantoes.map((p) => ({
      ref: {
        id: p.equipe.id,
        codigo: p.equipe.codigo,
        nome: p.equipe.nome ?? null,
        turno: p.equipe.turno as "D" | "N",
        hora_inicio: p.hora_inicio,
        hora_fim: p.hora_fim,
      } satisfies EquipeRef,
      plantao: p,
      escalados: [...(p.lider ? [p.lider.pessoa_id] : []), ...p.membros.map((m) => m.pessoa_id)],
    }));
  }

  /** Avisos de uma perna: quem entra já está no plantão, ou fica com dois plantões seguidos (só aviso). */
  function avisosDaPerna(entra: string, dia: string, inicio: string, fim: string, codigo: string): string[] {
    const avisos: string[] = [];
    const doDia = plantoesDoDia(dia).find((x) => x.ref.codigo === codigo);
    if (doDia?.escalados.includes(entra)) avisos.push(`${nome(entra)} já está neste plantão (${codigo}, ${ddmm(dia)}).`);
    const vizinhos = [-1, 0, 1].flatMap((n) => {
      const d = new Date(`${dia}T12:00:00Z`);
      d.setUTCDate(d.getUTCDate() + n);
      return plantoesDoDia(d.toISOString().slice(0, 10));
    });
    if (vizinhos.some((x) => x.escalados.includes(entra) && (x.plantao.fim === inicio || x.plantao.inicio === fim)))
      avisos.push(`${nome(entra)} fica com dois plantões seguidos.`);
    return avisos;
  }

  function plantaoCalendario(dia: string, x: ReturnType<typeof plantoesDoDia>[number]): PlantaoCalendario {
    const saidas: Saida[] = [];
    const entradas: Entrada[] = [];
    for (const o of bo.ocorrencias) {
      if (o.excluida) continue;
      const t = tipo(o.dados.tipo_id);
      const ate = o.dados.fim ?? o.dados.inicio;
      if (!t || o.dados.inicio > dia || ate < dia) continue;
      const motivo = MOTIVOS[t.efeito];
      if (motivo && o.pessoa_id && x.escalados.includes(o.pessoa_id)) {
        const oculto = papel === "consulta" && t.classe_sensibilidade !== "geral";
        saidas.push({
          pessoa_id: o.pessoa_id,
          motivo: oculto ? "ausencia" : motivo,
          rotulo: oculto ? "Ausência" : `${t.nome}${o.dados.fim && o.dados.fim !== o.dados.inicio ? ` até ${ddmm(o.dados.fim)}` : ""}`,
          ocorrencia_id: o.id,
          ate: o.dados.fim ?? null,
        });
      }
      if (t.efeito === "extra" || t.efeito === "extra_externo") {
        const coberta = o.dados.cobre_ocorrencia_id ? bo.ocorrencias.find((c) => c.id === o.dados.cobre_ocorrencia_id) : undefined;
        const aqui = coberta?.pessoa_id ? x.escalados.includes(coberta.pessoa_id) : x === plantoesDoDia(dia)[0] || x.ref.codigo === plantoesDoDia(dia)[0]?.ref.codigo;
        if (aqui)
          entradas.push({
            pessoa_id: o.pessoa_id,
            nome: nome(o.pessoa_id),
            externo: o.pessoa_id ? externo(o.pessoa_id) : true,
            motivo: "extra",
            cobre: coberta?.pessoa_id ?? null,
            ocorrencia_id: o.id,
          });
      }
    }
    const avisos: string[] = [];
    for (const t of trocas)
      for (const p of t.pernas)
        if (p.dia === dia && p.equipe.codigo === x.ref.codigo) {
          saidas.push({ pessoa_id: p.sai, motivo: "troca", rotulo: `Troca com ${nome(p.entra)}`, ocorrencia_id: p.ocorrencia_id, ate: null });
          entradas.push({ pessoa_id: p.entra, nome: nome(p.entra), externo: false, motivo: "troca", cobre: p.sai, ocorrencia_id: p.ocorrencia_id });
          avisos.push(...avisosDaPerna(p.entra, p.dia, p.inicio, p.fim, p.equipe.codigo).filter((a) => !a.includes("já está neste plantão")));
        }
    const feriado = b.feriados.find((f) => f.data === dia);
    return {
      dia,
      inicio: x.plantao.inicio,
      fim: x.plantao.fim,
      paridade: x.plantao.paridade,
      lider: x.plantao.lider?.pessoa_id ?? null,
      escalados: x.escalados,
      saidas,
      entradas,
      feriado_trabalhado: !!feriado,
      avisos,
    };
  }

  function calendario(mes: string, filtro: { equipe?: string | null; pessoa?: string | null }): CalendarioEscala {
    const dias = diasDoMes(mes);
    const equipes = new Map<string, EquipeCalendario>();
    const ids = new Set<string>();
    for (const dia of dias)
      for (const x of plantoesDoDia(dia)) {
        if (filtro.equipe && x.ref.id !== filtro.equipe) continue;
        const pc = plantaoCalendario(dia, x);
        if (filtro.pessoa && !pc.escalados.includes(filtro.pessoa) && !pc.entradas.some((e) => e.pessoa_id === filtro.pessoa)) continue;
        const e = equipes.get(x.ref.id) ?? { equipe: x.ref, membros: [], plantoes: [] };
        e.plantoes.push(pc);
        for (const id of pc.escalados) if (!e.membros.includes(id)) e.membros.push(id);
        for (const id of [...pc.escalados, ...pc.entradas.map((n) => n.pessoa_id)]) if (id) ids.add(id);
        equipes.set(x.ref.id, e);
      }
    for (const e of equipes.values()) e.membros.sort((a, c) => nome(a).localeCompare(nome(c), "pt-BR"));
    return {
      mes,
      dias: dias.map((dia) => ({ dia, feriado: b.feriados.find((f) => f.data === dia)?.nome ?? null })),
      pessoas: [...ids].map((id) => {
        const p = pessoa(id)!;
        return { pessoa_id: id, nome: p.nome, apelido: p.apelido ?? null, matricula: p.vinculos[0]?.matricula ?? null, externo: externo(id), telefone: p.telefone ?? null };
      }),
      equipes: [...equipes.values()].sort((a, c) => a.equipe.hora_inicio.localeCompare(c.equipe.hora_inicio) || a.equipe.codigo.localeCompare(c.equipe.codigo)),
    };
  }

  function montarTroca(p: PedidoTroca): TrocaVista | { erro: string } {
    const plantaoDe = (id: string, dia: string) => plantoesDoDia(dia).find((x) => x.escalados.includes(id));
    if (!pessoa(p.pessoa_a) || !pessoa(p.pessoa_b)) return { erro: "Escolha as duas pessoas." };
    if (p.pessoa_a === p.pessoa_b) return { erro: "A troca é entre duas pessoas diferentes." };
    const x = plantaoDe(p.pessoa_a, p.dia_x);
    if (!x) return { erro: `${nome(p.pessoa_a)} não está escalado(a) em ${ddmm(p.dia_x)}.` };
    const pernas: PernaTroca[] = [{ dia: p.dia_x, equipe: x.ref, inicio: x.plantao.inicio, fim: x.plantao.fim, sai: p.pessoa_a, entra: p.pessoa_b, ocorrencia_id: null }];
    if (p.dia_y) {
      const y = plantaoDe(p.pessoa_b, p.dia_y);
      if (!y) return { erro: `${nome(p.pessoa_b)} não está escalado(a) em ${ddmm(p.dia_y)}.` };
      pernas.push({ dia: p.dia_y, equipe: y.ref, inicio: y.plantao.inicio, fim: y.plantao.fim, sai: p.pessoa_b, entra: p.pessoa_a, ocorrencia_id: null });
    }
    return { id: null, pernas, avisos: pernas.flatMap((n) => avisosDaPerna(n.entra, n.dia, n.inicio, n.fim, n.equipe.codigo)) };
  }

  const rotas: Rotas = {
    "GET /api/v1/escala/calendario": (req) => {
      const q = new URL(req.url).searchParams;
      const mes = q.get("mes") ?? "";
      if (!/^\d{4}-\d{2}$/.test(mes)) return recusa(422, "invalido", "mês inválido (use AAAA-MM)");
      return json(200, calendario(mes, { equipe: q.get("equipe"), pessoa: q.get("pessoa") }));
    },
    "POST /api/v1/trocas": async (req) => {
      if (papel === "consulta") return recusa(403, "proibido", "A Consulta só vê a escala.");
      const p = (await req.json()) as PedidoTroca;
      const t = montarTroca(p);
      if ("erro" in t) return recusa(422, "troca_invalida", t.erro);
      if (new URL(req.url).searchParams.get("simular") === "true") return json(200, t);
      const id = `tr-${++seq}`;
      const pernas = t.pernas.map((n, i) => ({ ...n, ocorrencia_id: `${id}-${i + 1}` }));
      trocas.push({ id, pernas });
      return json(201, { ...t, id, pernas });
    },
  };
  return { rotas, trocas };
}
