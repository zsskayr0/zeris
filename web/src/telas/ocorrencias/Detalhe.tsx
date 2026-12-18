// Detalhe da ocorrência (F2): o que o clique numa linha abre. Mostra tudo o que a lista resume (tipo, pessoa, período,
// horas, observação, origem, extra) e leva adiante: editar, excluir, ver a pessoa e filtrar a lista por ela. Só dados
// que a lista já traz; sem valores de VA/VT/folha. No celular, o `Dialogo` sobe de baixo.
import { useQueryClient } from "@tanstack/react-query";
import { Link2, ListFilter, Paperclip, Pencil, Trash2, UserRound } from "lucide-react";
import { type ReactNode, useState } from "react";
import { desfazerOcorrencia, excluirOcorrenciaGrade, type LinhaGrade, MODALIDADES } from "@/api/ocorrencias";
import { Avatar } from "@/componentes/Avatar";
import { formatarReais } from "@/componentes/pessoas/edicao";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Dialogo } from "@/componentes/ui/dialogo";
import { formatarData } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { IconeDoTipo } from "@/lib/ocorrencia-visual";
import { diaSemanaCurto, formatarPercentual, resumoDias, textoImpacto } from "@/telas/ocorrencias/entrada";
import { Impacto } from "@/telas/ocorrencias/Grade";
import { quantidadeNaLista } from "@/telas/ocorrencias/Lista";

export const ROTULO_ORIGEM: Record<string, string> = {
  manual: "Lançada aqui",
  importacao: "Importada",
  legado_planilha: "Planilha antiga",
  marqponto: "Ponto",
};

/** "1 h 30 min", "45 min", "2 h". */
export function horasPorExtenso(min: number): string {
  const h = Math.floor(min / 60);
  const m = min % 60;
  return [h > 0 && `${h} h`, m > 0 && `${m} min`].filter(Boolean).join(" ") || "0 min";
}

function Linha({ rotulo, children }: { rotulo: string; children: ReactNode }) {
  return (
    <>
      <dt className="text-sm text-texto-suave">{rotulo}</dt>
      <dd className="col-span-2 min-w-0 break-words">{children}</dd>
    </>
  );
}

export function DetalheOcorrencia({
  linha,
  podeEditar,
  editavel,
  aoFechar,
  aoEditar,
  aoVerPessoa,
  aoFiltrarPessoa,
}: {
  linha: LinhaGrade | null;
  podeEditar: boolean;
  /** A grade sabe editar esta linha (completa e não é troca). */
  editavel: boolean;
  aoFechar: () => void;
  aoEditar: (l: LinhaGrade) => void;
  aoVerPessoa: (pessoaId: string) => void;
  aoFiltrarPessoa: (pessoaId: string) => void;
}) {
  return (
    <Dialogo
      aberto={!!linha}
      aoFechar={aoFechar}
      titulo="Detalhe da ocorrência"
      descricao={linha ? `${linha.tipo_nome} de ${linha.pessoa_nome ?? linha.extra?.fornecedor_nome ?? "—"}` : undefined}
      className="md:w-xl"
    >
      {linha && <Corpo l={linha} podeEditar={podeEditar} editavel={editavel} aoFechar={aoFechar} aoEditar={aoEditar} aoVerPessoa={aoVerPessoa} aoFiltrarPessoa={aoFiltrarPessoa} />}
    </Dialogo>
  );
}

function Corpo({
  l,
  podeEditar,
  editavel,
  aoFechar,
  aoEditar,
  aoVerPessoa,
  aoFiltrarPessoa,
}: {
  l: LinhaGrade;
  podeEditar: boolean;
  editavel: boolean;
  aoFechar: () => void;
  aoEditar: (l: LinhaGrade) => void;
  aoVerPessoa: (pessoaId: string) => void;
  aoFiltrarPessoa: (pessoaId: string) => void;
}) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [confirmando, setConfirmando] = useState(false);
  const [excluindo, setExcluindo] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const nome = l.pessoa_nome ?? l.extra?.fornecedor_nome ?? "—";
  const x = l.extra;
  const modalidade = x ? (MODALIDADES.find((m) => m.valor === x.modalidade)?.rotulo ?? x.modalidade_rotulo) : null;
  const qtd = quantidadeNaLista(l);
  const impacto = [resumoDias(l.impacto), textoImpacto(l.impacto)].filter(Boolean).join(" · ");

  function recarregar() {
    void qc.invalidateQueries({ queryKey: ["ocorrencias", "grade"] });
    void qc.invalidateQueries({ queryKey: ["escala"] });
  }

  async function excluir() {
    setExcluindo(true);
    setErro(null);
    try {
      await excluirOcorrenciaGrade(l.id);
      recarregar();
      aoFechar();
      avisar(`${l.tipo_nome} de ${l.pessoa_nome ?? "terceirizado"} excluída.`, "sucesso", {
        acao: {
          rotulo: "Desfazer",
          aoClicar: () =>
            void desfazerOcorrencia(l.id)
              .then(() => {
                recarregar();
                avisar("Exclusão desfeita.", "sucesso");
              })
              .catch((e) => avisar(mensagemDeErro(e) ?? "Não foi possível desfazer.", "perigo")),
        },
      });
    } catch (e) {
      setErro(mensagemDeErro(e) ?? "Não foi possível excluir.");
      setExcluindo(false);
    }
  }

  return (
    <div className="flex flex-col gap-5">
      <div className="flex items-center gap-3">
        {l.pessoa_id ? <Avatar nome={nome} login={l.pessoa_id} matiz={null} simbolo={null} className="size-12 text-base" /> : <span aria-hidden className="size-12 shrink-0" />}
        <div className="flex min-w-0 flex-1 flex-col">
          <span className="flex items-center gap-2">
            <span className="truncate text-lg font-semibold">{nome}</span>
            {l.matricula != null && <span className="font-mono text-sm text-texto-fraco">#{l.matricula}</span>}
            {l.equipe_codigo && <span className="rounded-md bg-texto/6 px-1.5 text-xs text-texto-suave">{l.equipe_codigo}</span>}
          </span>
          <span className="flex items-center gap-2 text-texto-suave">
            <IconeDoTipo efeito={l.efeito} />
            {l.tipo_nome}
          </span>
        </div>
      </div>

      <dl className="grid grid-cols-3 gap-x-4 gap-y-2.5">
        <Linha rotulo="Período">
          <span className="tabular-nums">
            {formatarData(l.inicio)}
            {l.fim && l.fim !== l.inicio ? ` a ${formatarData(l.fim)}` : !l.fim && l.efeito === "afastamento" ? " → sem volta" : ""}
          </span>
          <span className="text-sm text-texto-suave">
            {" "}
            · {diaSemanaCurto(l.inicio)}
            {qtd && ` · ${qtd}`}
          </span>
        </Linha>
        {l.minutos != null && <Linha rotulo="Horas">{horasPorExtenso(l.minutos)}</Linha>}
        {l.observacao && <Linha rotulo="Observação">“{l.observacao}”</Linha>}
        {x && (
          <Linha rotulo="Extra">
            <span className="flex flex-col">
              <span>
                {modalidade}
                {x.fornecedor_nome && ` · ${x.fornecedor_nome}`}
              </span>
              <span className="text-sm text-texto-suave">
                {[
                  x.modalidade === "interno_holerite" ? (x.percentual != null ? formatarPercentual(x.percentual) : null) : x.valor_centavos != null ? formatarReais(x.valor_centavos) : null,
                  x.modalidade === "interno_holerite" ? null : x.pagamento === "pago" ? (x.pago_em ? `pago em ${formatarData(x.pago_em)}` : "pago") : "a pagar",
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </span>
            </span>
          </Linha>
        )}
        {l.cobre && (
          <Linha rotulo="Cobre">
            <span className="flex items-center gap-1.5">
              <Link2 aria-hidden className="size-4 text-texto-suave" />
              {l.cobre.tipo_nome} de {formatarData(l.cobre.inicio)}
            </span>
          </Linha>
        )}
        {l.troca && <Linha rotulo="Troca">Com {l.troca.substituto_nome}</Linha>}
        {(impacto || l.avisos.length > 0) && (
          <Linha rotulo="Efeito">
            <Impacto texto={impacto} avisos={l.avisos} />
          </Linha>
        )}
        <Linha rotulo="Origem">
          {l.importacao ? `Importada, linha ${l.importacao.linha}` : (ROTULO_ORIGEM[l.origem] ?? l.origem)}
        </Linha>
        {(l.anexos > 0 || l.sem_anexo) && (
          <Linha rotulo="Anexos">
            {l.anexos > 0 ? (
              <span className="flex items-center gap-1.5">
                <Paperclip aria-hidden className="size-4" />
                {l.anexos}
              </span>
            ) : (
              <span className="text-aviso">sem anexo</span>
            )}
          </Linha>
        )}
      </dl>

      {erro && <Aviso tom="perigo">{erro}</Aviso>}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap gap-2">
          {l.pessoa_id && (
            <>
              <Botao variante="secundaria" tamanho="pequeno" onClick={() => aoVerPessoa(l.pessoa_id!)}>
                <UserRound aria-hidden className="size-4" />
                Ver pessoa
              </Botao>
              <Botao variante="secundaria" tamanho="pequeno" onClick={() => aoFiltrarPessoa(l.pessoa_id!)}>
                <ListFilter aria-hidden className="size-4" />
                Ocorrências de {nome.split(" ")[0]}
              </Botao>
            </>
          )}
        </div>
        {podeEditar && editavel && (
          <div className="flex flex-wrap gap-2">
            {confirmando ? (
              <>
                <Botao variante="fantasma" tamanho="pequeno" onClick={() => setConfirmando(false)} disabled={excluindo}>
                  Voltar
                </Botao>
                <Botao variante="perigo" tamanho="pequeno" carregando={excluindo} onClick={() => void excluir()}>
                  Confirmar exclusão
                </Botao>
              </>
            ) : (
              <>
                <Botao variante="fantasma" tamanho="pequeno" onClick={() => setConfirmando(true)}>
                  <Trash2 aria-hidden className="size-4" />
                  Excluir
                </Botao>
                <Botao tamanho="pequeno" onClick={() => aoEditar(l)}>
                  <Pencil aria-hidden className="size-4" />
                  Editar
                </Botao>
              </>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
