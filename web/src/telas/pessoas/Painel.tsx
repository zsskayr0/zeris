// Pessoas › painel ao lado da lista: o resumo da ficha, sem sair da tabela. Usa só o que a ficha já busca, então o
// recorte de sensibilidade é o do servidor. Em tela larga fica ao lado; abaixo disso, vira gaveta sobre um véu.
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ArrowUpRight, X } from "lucide-react";
import { type ReactNode, useEffect, useRef, useSyncExternalStore } from "react";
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

/** Abaixo disto não cabem a tabela e o painel lado a lado (inclui 1920 com zoom de 150%). */
const CONSULTA_ESTREITA = "(max-width: 95.99rem)";
const assinar = (aviso: () => void) => {
  const m = globalThis.matchMedia?.(CONSULTA_ESTREITA);
  m?.addEventListener("change", aviso);
  return () => m?.removeEventListener("change", aviso);
};
const useEstreita = () => useSyncExternalStore(assinar, () => globalThis.matchMedia?.(CONSULTA_ESTREITA).matches === true);

type Props = { id: string; em: string | undefined; aoFechar: () => void };

export function PainelPessoa(props: Props) {
  const estreita = useEstreita();
  const fechar = useRef(props.aoFechar);
  fechar.current = props.aoFechar;

  // Ao fechar, o foco volta para a linha de onde se veio.
  useEffect(() => {
    const antes = document.activeElement as HTMLElement | null;
    return () => {
      if (!document.activeElement || document.activeElement === document.body) antes?.focus();
    };
  }, []);

  // Ao lado da lista não há modal: o Esc é ouvido na janela, sem passar por cima de um balão ou diálogo aberto.
  useEffect(() => {
    if (estreita) return;
    const tecla = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !e.defaultPrevented && !document.querySelector('dialog[open], [role="dialog"]')) fechar.current();
    };
    window.addEventListener("keydown", tecla);
    return () => window.removeEventListener("keydown", tecla);
  }, [estreita]);

  if (estreita) return <Gaveta {...props} />;
  return (
    <aside aria-label="Resumo da pessoa" style={{ height: "calc(100dvh - 5rem)" }} className="anima-painel sticky top-14 flex w-88 shrink-0 flex-col overflow-hidden rounded-3xl bg-superficie shadow-suave">
      <Conteudo key={props.id} {...props} />
    </aside>
  );
}

function Gaveta(props: Props) {
  const ref = useRef<HTMLDialogElement>(null);
  useTravaRolagem(true);
  useEffect(() => {
    if (!ref.current?.open) ref.current?.showModal();
  }, []);
  return (
    <dialog
      ref={ref}
      aria-label="Resumo da pessoa"
      onClose={props.aoFechar}
      onKeyDown={(e) => {
        if (e.key !== "Escape") return;
        e.preventDefault();
        props.aoFechar();
      }}
      onClick={(e) => {
        if (e.target === e.currentTarget) props.aoFechar();
      }}
      className="dialogo gaveta vidro-elevado mt-0 mr-0 mb-0 ml-auto h-dvh max-h-dvh w-96 max-w-full overflow-hidden p-0 text-texto shadow-elevada sm:rounded-l-3xl"
    >
      <div className="flex h-full flex-col">
        <Conteudo key={props.id} {...props} />
      </div>
    </dialog>
  );
}

function Conteudo({ id, em, aoFechar }: Props) {
  const pessoa = useQuery(consultaPessoa(id));
  const p = pessoa.data;
  return (
    <>
      <div className="flex shrink-0 items-start gap-3 px-5 pt-4 pb-3">
        {p ? (
          <Cabecalho p={p} />
        ) : (
          <span className="flex flex-1 flex-col gap-2" aria-busy={pessoa.isPending}>
            {pessoa.isPending && <span className="esqueleto h-10 rounded-xl" />}
          </span>
        )}
        <button
          type="button"
          aria-label="Fechar"
          onClick={aoFechar}
          className="grid size-8 shrink-0 place-items-center rounded-full bg-texto/8 text-texto-suave transition-colors hover:bg-texto/14 hover:text-texto"
        >
          <X aria-hidden className="size-4" />
        </button>
      </div>
      <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto overscroll-contain px-5 pb-4">
        {pessoa.isError && <Aviso tom="perigo">{mensagemDeErro(pessoa.error)}</Aviso>}
        {p && <Resumo p={p} />}
      </div>
      <div className="shrink-0 border-t border-texto/8 px-5 py-3">
        <Link
          to="/pessoas/$id"
          params={{ id }}
          search={em ? { em } : {}}
          className="flex h-10 items-center justify-center gap-2 rounded-xl bg-primaria font-semibold text-sobre-primaria transition-transform duration-200 ease-mola active:scale-98"
        >
          Abrir ficha
          <ArrowUpRight aria-hidden className="size-4" />
        </Link>
      </div>
    </>
  );
}

function Cabecalho({ p }: { p: PerfilCompleto }) {
  const v = vinculoAtual(p);
  return (
    <>
      <Avatar nome={p.nome} login={p.id} matiz={null} simbolo={null} foto={p.usuario ? urlFoto(p.usuario.id, p.usuario.foto) : null} className="size-12 shrink-0 text-base" />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <h2 className="text-lg leading-tight font-bold">{p.nome}</h2>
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
