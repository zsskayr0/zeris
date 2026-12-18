// Pessoas › janela da pessoa sobre a lista (véu escuro e desfocado): o resumo da
// ficha, sem sair da tabela. Usa só o que a ficha já busca, então o recorte de sensibilidade é o do servidor.
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ArrowUpRight, ListFilter, UserRound, X } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import type { PerfilCompleto } from "@/api/ficha";
import { consultaGrade } from "@/api/ocorrencias";
import { consultaCargos, consultaEquipes, consultaPessoa } from "@/api/pessoas";
import { Avatar } from "@/componentes/Avatar";
import { Linha } from "@/componentes/pessoas/edicao";
import { EtiquetaVinculo, Matricula, SeloSituacao } from "@/componentes/pessoas/etiquetas";
import { emAberto, linhaEscala, vigenteEm, vinculoAtual } from "@/componentes/pessoas/vinculo";
import { Aviso } from "@/componentes/ui/aviso";
import { formatarData, formatarDataCurta, hoje, tempoEntre } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { urlFoto } from "@/lib/foto";
import { useTravaRolagem } from "@/lib/trava-rolagem";

/** Tempo da animação de saída (`.dialogo.janela[data-saindo]`). */
const SAIDA_MS = 180;

type Props = { id: string; em: string | undefined; aoFechar: () => void };

export function PainelPessoa({ id, em, aoFechar }: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  const [saindo, setSaindo] = useState(false);
  const espera = useRef<ReturnType<typeof setTimeout>>(undefined);
  const pessoa = useQuery(consultaPessoa(id));
  const p = pessoa.data;
  useTravaRolagem(true);

  useEffect(() => {
    // Ao fechar, o foco volta para a linha de onde se veio.
    const antes = document.activeElement as HTMLElement | null;
    if (!ref.current?.open) ref.current?.showModal();
    // O foco vai para a janela em si (Esc funciona e nenhum botão nasce com o anel de foco).
    ref.current?.focus();
    return () => {
      clearTimeout(espera.current);
      if (!document.activeElement || document.activeElement === document.body || ref.current?.contains(document.activeElement)) antes?.focus();
    };
  }, []);

  function fechar() {
    if (saindo) return;
    setSaindo(true);
    espera.current = setTimeout(aoFechar, SAIDA_MS);
  }

  return (
    <dialog
      ref={ref}
      tabIndex={-1}
      aria-label="Resumo da pessoa"
      data-saindo={saindo || undefined}
      onClose={aoFechar}
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        e.preventDefault();
        fechar();
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) fechar();
      }}
      // 30% mais larga que os 72rem anteriores, com folga nas bordas em tela menor.
      style={{ width: "min(94rem, calc(100vw - 3rem))", maxWidth: "none" }}
      className="dialogo janela m-auto overflow-hidden rounded-2xl border border-texto/10 bg-superficie p-0 text-texto shadow-elevada outline-none"
    >
      {/* A altura toda da tela, com folga em cima e embaixo (menor em tela baixa). */}
      <div style={{ height: "calc(100dvh - clamp(2rem, 10dvh, 8rem))" }} className="flex flex-col">
        <div className="flex h-10 shrink-0 items-center gap-2 border-b border-texto/10 bg-superficie-elevada pr-1.5 pl-3.5">
          <UserRound aria-hidden className="size-3.5 shrink-0 text-texto-fraco" />
          <span className="min-w-0 flex-1 truncate text-xs font-medium text-texto-suave">{p?.nome ?? "Pessoa"}</span>
          <button type="button" aria-label="Fechar" onClick={fechar} className="grid size-7 shrink-0 place-items-center rounded-md text-texto-fraco transition-colors hover:bg-texto/8 hover:text-texto">
            <X aria-hidden className="size-4" />
          </button>
        </div>
        <div className="sem-barra flex min-h-0 flex-1 flex-col gap-10 overflow-y-auto overscroll-contain p-6 md:p-16" aria-busy={pessoa.isPending}>
          {pessoa.isError && <Aviso tom="perigo">{mensagemDeErro(pessoa.error)}</Aviso>}
          {pessoa.isPending && <span className="esqueleto h-48 shrink-0 rounded-xl" />}
          {p && (
            <>
              <div className="flex items-center gap-4">
                <Cabecalho p={p} />
              </div>
              <div className="grid gap-x-16 gap-y-10 sm:grid-cols-2">
                <Resumo p={p} />
              </div>
            </>
          )}
        </div>
        <div className="flex shrink-0 justify-end gap-3 border-t border-texto/8 px-6 py-5 max-sm:flex-col md:px-16">
          <Link
            to="/ocorrencias"
            search={{ pessoa: id } as never}
            className="flex h-10 items-center justify-center gap-2 rounded-xl px-5 font-semibold text-texto-suave transition-colors hover:bg-texto/6 hover:text-texto"
          >
            <ListFilter aria-hidden className="size-4" />
            Ocorrências
          </Link>
          <Link
            to="/pessoas/$id"
            params={{ id }}
            search={em ? { em } : {}}
            className="flex h-10 items-center justify-center gap-2 rounded-xl bg-primaria px-5 font-semibold text-sobre-primaria transition-transform duration-200 ease-mola active:scale-98 max-sm:w-full"
          >
            Abrir ficha
            <ArrowUpRight aria-hidden className="size-4" />
          </Link>
        </div>
      </div>
    </dialog>
  );
}

function Cabecalho({ p }: { p: PerfilCompleto }) {
  const v = vinculoAtual(p);
  return (
    <>
      <Avatar nome={p.nome} login={p.id} matiz={null} simbolo={null} foto={p.usuario ? urlFoto(p.usuario.id, p.usuario.foto) : null} className="size-20 shrink-0 text-2xl" />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <h2 className="text-3xl leading-tight font-bold">{p.nome}</h2>
        {p.apelido && <p className="text-sm text-texto-suave">{p.apelido}</p>}
        <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-sm">
          <Matricula n={p.matricula} className="font-semibold text-texto-suave" />
          <SeloSituacao situacao={p.situacao} />
          {v && <EtiquetaVinculo tipo={v.tipo} />}
        </p>
      </div>
    </>
  );
}

function Secao({ titulo, children }: { titulo: string; children: ReactNode }) {
  return (
    <section aria-label={titulo}>
      <h3 className="mb-1 text-xs font-semibold tracking-wide text-texto-fraco uppercase">{titulo}</h3>
      {children}
    </section>
  );
}

function Resumo({ p }: { p: PerfilCompleto }) {
  const { data: cargos } = useQuery(consultaCargos);
  const { data: equipes } = useQuery(consultaEquipes);
  const hj = hoje();
  const v = vinculoAtual(p);
  const ref = v?.encerramento && v.encerramento < hj ? v.encerramento : hj;
  const cargo = v && vigenteEm(v.cargo, ref)?.valor;
  const escala = v && vigenteEm(v.escala, ref)?.valor;
  const beneficios = v && emAberto(v) ? vigenteEm(v.elegibilidade, hj)?.valor : undefined;
  const externo = v?.tipo === "externo_extra";
  return (
    <>
      <Secao titulo="Trabalho">
        <dl className="flex flex-col">
          {v && !externo && (
            <>
              <Linha rotulo="Cargo">{cargo?.nome ?? "—"}</Linha>
              <Linha rotulo="Escala">{escala ? linhaEscala(escala, equipes, cargos?.find((c) => c.id === cargo?.id)) : "—"}</Linha>
              <Linha rotulo="Plantão">{escala?.equipe ? `${escala.equipe.codigo} (${escala.equipe.turno === "N" ? "noturno" : "diurno"})` : "—"}</Linha>
            </>
          )}
          <Linha rotulo="Admissão">
            <span className="tabular-nums">{v?.inicio ? formatarData(v.inicio) : v && !externo ? "a confirmar" : "—"}</span>
          </Linha>
          {v?.inicio && emAberto(v) && <Linha rotulo="Tempo de casa">{tempoEntre(v.inicio, hj)}</Linha>}
          {v?.encerramento && <Linha rotulo="Desligamento">{formatarData(v.encerramento)}</Linha>}
        </dl>
      </Secao>
      <Secao titulo="Contato">
        <dl className="flex flex-col">
          <Linha rotulo="Telefone">
            {p.telefone ? (
              <a href={`tel:${p.telefone.replace(/\D/g, "")}`} className="tabular-nums hover:underline">
                {p.telefone}
              </a>
            ) : (
              "—"
            )}
          </Linha>
          <Linha rotulo="E-mail">
            <span className="break-all">{p.email ?? "—"}</span>
          </Linha>
        </dl>
      </Secao>
      <Secao titulo="Benefícios">
        {!p.visivel.beneficios ? (
          <p className="text-sm text-texto-fraco">Seu acesso não inclui os benefícios.</p>
        ) : !(v && emAberto(v)) ? (
          <p className="text-sm text-texto-fraco">Sem vínculo aberto.</p>
        ) : (
          <dl className="flex flex-col">
            <Linha rotulo="VA">{beneficios?.va ? "Sim" : "Não"}</Linha>
            <Linha rotulo="VT">{beneficios?.vt ? "Sim" : "Não"}</Linha>
          </dl>
        )}
      </Secao>
      <UltimasOcorrencias pessoaId={p.id} />
    </>
  );
}

/** As ocorrências do mês e do anterior (a mesma consulta da aba Ocorrências), da mais recente para a mais antiga. */
function UltimasOcorrencias({ pessoaId }: { pessoaId: string }) {
  const [ano, mes] = hoje().split("-").map(Number) as [number, number];
  const atual = hoje().slice(0, 7);
  const anterior = mes === 1 ? `${ano - 1}-12` : `${ano}-${String(mes - 1).padStart(2, "0")}`;
  const a = useQuery(consultaGrade({ competencia: atual, pessoa: pessoaId }));
  const b = useQuery(consultaGrade({ competencia: anterior, pessoa: pessoaId }));
  // Um afastamento que atravessa os meses vem nas duas consultas.
  const itens = [...new Map([...(a.data?.itens ?? []), ...(b.data?.itens ?? [])].map((o) => [o.id, o])).values()].sort((x, y) => y.inicio.localeCompare(x.inicio)).slice(0, 5);
  const erro = a.error ?? b.error;
  return (
    <Secao titulo="Últimas ocorrências">
      {erro ? (
        <Aviso tom="perigo">{mensagemDeErro(erro)}</Aviso>
      ) : a.isPending || b.isPending ? (
        <span aria-hidden className="esqueleto block h-8 rounded-xl" />
      ) : itens.length === 0 ? (
        <p className="text-sm text-texto-fraco">Nenhuma neste mês e no anterior.</p>
      ) : (
        <ul className="flex flex-col">
          {itens.map((o) => (
            <li key={o.id} className="flex justify-between gap-3 border-t border-texto/6 py-1.5 text-sm first:border-t-0">
              <span className="min-w-0">{o.tipo_nome}</span>
              <span className="shrink-0 text-texto-suave tabular-nums">
                {formatarDataCurta(o.inicio)}
                {o.fim && o.fim !== o.inicio && ` a ${formatarDataCurta(o.fim)}`}
              </span>
            </li>
          ))}
        </ul>
      )}
    </Secao>
  );
}
