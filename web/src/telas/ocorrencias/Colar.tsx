// Colar linhas (ZERIS-FRONTEND §4, F2 fatia 1): a planilha colada vira uma prévia; nome desconhecido fica em vermelho com
// sugestões; "Gravar N linhas" é tudo ou nada e se desfaz pelo lote. Extra não entra por colagem (vai pela grade).
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { CircleAlert, CircleCheck, ClipboardPaste, Trash2 } from "lucide-react";
import { useId, useRef, useState } from "react";
import { desfazerLote } from "@/api/lote";
import { gravarColagem, type LinhaColada, previaColagem } from "@/api/ocorrencias";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Dialogo } from "@/componentes/ui/dialogo";
import { normalizarBusca } from "@/componentes/ui/seletor";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { ddmm, diaSemanaCurto, textoImpacto } from "@/telas/ocorrencias/entrada";

/** Uma linha por ocorrência: data, pessoa, tipo, até (opcional), observação (opcional); tab (planilha) ou ";". */
export function lerColagem(texto: string): LinhaColada[] {
  const linhas: LinhaColada[] = [];
  for (const bruta of texto.split(/\r?\n/)) {
    if (!bruta.trim()) continue;
    const c = (bruta.includes("\t") ? bruta.split("\t") : bruta.split(";")).map((x) => x.trim());
    // Cabeçalho copiado junto com a planilha.
    if (linhas.length === 0 && normalizarBusca(c[0] ?? "") === "data") continue;
    linhas.push({ inicio: c[0] ?? "", pessoa: c[1] ?? "", tipo: c[2] ?? "", fim: c[3] || null, observacao: c.slice(4).join(" ").trim() || null });
  }
  return linhas;
}

export function ColarLinhas({ aberto, aoFechar, competencia }: { aberto: boolean; aoFechar: () => void; competencia: string }) {
  return (
    <Dialogo
      aberto={aberto}
      aoFechar={aoFechar}
      titulo="Colar linhas"
      className="sm:max-w-5xl"
    >
      {aberto && <Conteudo aoFechar={aoFechar} competencia={competencia} />}
    </Dialogo>
  );
}

function Conteudo({ aoFechar, competencia }: { aoFechar: () => void; competencia: string }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const id = useId();
  const [texto, setTexto] = useState("");
  const [linhas, setLinhas] = useState<LinhaColada[] | null>(null);
  const [gravando, setGravando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  const chave = useRef(crypto.randomUUID());
  const ano = Number(competencia.slice(0, 4));

  const previa = useQuery({
    queryKey: ["ocorrencias", "colagem", ano, linhas],
    queryFn: () => previaColagem(ano, linhas!),
    enabled: !!linhas?.length,
    retry: false,
  });
  const itens = previa.data?.linhas ?? [];
  // Válida = tem `dados` e nenhum `erro` (o servidor pode devolver os dados parciais junto com o erro).
  const valida = (x: (typeof itens)[number] | undefined) => !!x?.dados && !x.erro;
  const validas = previa.data?.validas ?? 0;
  const tudoCerto = !!linhas?.length && validas === linhas.length && itens.length === linhas.length && itens.every(valida);

  const mudarLinhas = (l: LinhaColada[]) => {
    setLinhas(l.length ? l : null);
    setErro(null);
    // Outro conjunto de linhas é outro pedido: nova chave de idempotência.
    chave.current = crypto.randomUUID();
  };

  async function gravar() {
    if (!tudoCerto || gravando) return;
    setGravando(true);
    setErro(null);
    try {
      const r = await gravarColagem(itens.map((x) => x.dados!), chave.current);
      void qc.invalidateQueries({ queryKey: ["ocorrencias", "grade"] });
      const n = r.ids.length;
      avisar(`${n} ${n === 1 ? "ocorrência lançada" : "ocorrências lançadas"}.`, "sucesso", {
        acao: {
          rotulo: "Desfazer",
          aoClicar: () =>
            void desfazerLote(r.lote_id)
              .then(() => {
                void qc.invalidateQueries({ queryKey: ["ocorrencias", "grade"] });
                avisar("Colagem desfeita.", "sucesso");
              })
              .catch((e) => avisar(mensagemDeErro(e) ?? "Não foi possível desfazer.", "perigo")),
        },
      });
      aoFechar();
    } catch (e) {
      setErro(mensagemDeErro(e) ?? "Não foi possível gravar.");
      setGravando(false);
    }
  }

  if (!linhas) {
    const lidas = lerColagem(texto);
    return (
      <div className="flex flex-col gap-4 px-6 pt-2 pb-6">
        <div className="flex flex-col gap-1.5">
          <label htmlFor={id} className="text-sm font-medium text-texto-suave">
            Linhas
          </label>
          <textarea
            id={id}
            data-autofocus
            rows={8}
            value={texto}
            spellCheck={false}
            onChange={(e) => setTexto(e.target.value)}
            aria-describedby={`${id}-dica`}
            placeholder={"12/11\tNome da pessoa\tAtestado\t14/11\n13/11\tOutra pessoa\tF"}
            className="min-h-48 resize-y rounded-xl border border-borda-controle bg-campo px-3.5 py-2.5 font-mono text-sm text-texto transition-all duration-200 placeholder:text-texto-fraco focus-visible:border-primaria focus-visible:ring-3 focus-visible:ring-primaria/25 focus-visible:outline-none"
          />
          <p id={`${id}-dica`} className="text-sm text-texto-fraco">
            Uma ocorrência por linha, nesta ordem: data, pessoa, tipo (nome ou atalho), até e observação (as duas últimas são opcionais). Datas
            em dd/mm usam o ano de {ano}. Em afastamento, "até" vazio é sem data de volta. Extra se lança pela grade.
          </p>
        </div>
        <div className="flex justify-end gap-2">
          <Botao variante="fantasma" onClick={aoFechar}>
            Cancelar
          </Botao>
          <Botao onClick={() => mudarLinhas(lidas)} disabled={lidas.length === 0}>
            <ClipboardPaste aria-hidden className="size-4" />
            {lidas.length ? `Ver prévia de ${lidas.length} ${lidas.length === 1 ? "linha" : "linhas"}` : "Ver prévia"}
          </Botao>
        </div>
      </div>
    );
  }

  const comErro = itens.filter((x) => !valida(x)).length;
  return (
    <div className="flex min-h-0 flex-col gap-4 px-6 pt-2 pb-6">
      <div className="min-h-0 overflow-auto rounded-2xl bg-superficie/60">
        <table aria-label="Prévia das linhas coladas" aria-busy={previa.isFetching || undefined} className="w-full border-separate border-spacing-0 text-sm">
          <thead>
            <tr className="text-left text-xs font-semibold tracking-wide text-texto-fraco uppercase">
              <th scope="col" className="w-10 px-2 py-2 text-right">
                #
              </th>
              <th scope="col" className="px-2 py-2">
                Data
              </th>
              <th scope="col" className="px-2 py-2">
                Pessoa
              </th>
              <th scope="col" className="px-2 py-2">
                Tipo
              </th>
              <th scope="col" className="px-2 py-2">
                Impacto
              </th>
              <th scope="col" className="w-10 px-2 py-2">
                <span className="sr-only">Remover</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {linhas.map((l, i) => {
              const p = itens[i];
              const ok = valida(p);
              return (
                <tr key={`${i}-${l.pessoa}`} className={cn(p && !ok && "bg-perigo-fundo")}>
                  <td className="border-t border-texto/6 px-2 py-2 text-right align-top text-texto-fraco tabular-nums">{i + 1}</td>
                  <td className="border-t border-texto/6 px-2 py-2 align-top whitespace-nowrap tabular-nums">
                    {p?.inicio ? (
                      <>
                        {ddmm(p.inicio)} <span className="text-texto-fraco">{diaSemanaCurto(p.inicio)}</span>
                        {p.sem_volta ? (
                          <span className="text-aviso"> sem volta</span>
                        ) : (
                          p.fim && p.fim !== p.inicio && <span className="text-texto-suave"> a {ddmm(p.fim)}</span>
                        )}
                      </>
                    ) : (
                      <span className={cn(p && "text-perigo")}>{l.inicio}</span>
                    )}
                  </td>
                  <td className="border-t border-texto/6 px-2 py-2 align-top">
                    {p?.pessoa ? (
                      <span className="flex items-center gap-2">
                        <span className="font-medium">{p.pessoa.nome}</span>
                        {p.pessoa.equipe_codigo && <span className="rounded-md bg-texto/6 px-1.5 text-xs text-texto-suave">{p.pessoa.equipe_codigo}</span>}
                      </span>
                    ) : (
                      <span className="flex flex-col gap-1">
                        <span className={cn("font-medium", p && "text-perigo")}>{l.pessoa || "(sem nome)"}</span>
                        {p && p.sugestoes.length > 0 && (
                          <span className="flex flex-wrap items-center gap-1">
                            <span className="text-xs text-texto-suave">Quis dizer</span>
                            {p.sugestoes.slice(0, 4).map((s) => (
                              <button
                                key={s.pessoa_id}
                                type="button"
                                onClick={() => mudarLinhas(linhas.map((x, k) => (k === i ? { ...x, pessoa: s.nome } : x)))}
                                className="rounded-full bg-texto/8 px-2.5 py-0.5 text-xs font-medium hover:bg-texto/14"
                              >
                                {s.nome}
                              </button>
                            ))}
                          </span>
                        )}
                      </span>
                    )}
                  </td>
                  <td className="border-t border-texto/6 px-2 py-2 align-top">
                    <span className={cn(p && !p.tipo_id && "text-perigo")}>{p?.tipo_nome ?? l.tipo}</span>
                  </td>
                  <td className="border-t border-texto/6 px-2 py-2 align-top">
                    {p?.erro ? (
                      <span className="flex items-start gap-1 text-perigo">
                        <CircleAlert aria-hidden className="mt-0.5 size-4 shrink-0" />
                        {p.erro}
                      </span>
                    ) : p?.impacto ? (
                      <span className="flex items-center gap-1">
                        <CircleCheck aria-hidden className="size-4 shrink-0 text-sucesso" />
                        {textoImpacto(p.impacto)}
                        {p.duplicatas.length > 0 && <span className="text-xs text-aviso"> · já existe uma parecida</span>}
                      </span>
                    ) : p ? (
                      <span aria-hidden className="text-texto-fraco">
                        —
                      </span>
                    ) : null}
                  </td>
                  <td className="border-t border-texto/6 px-1 py-1 align-top">
                    <button
                      type="button"
                      aria-label={`Remover a linha ${i + 1}`}
                      onClick={() => mudarLinhas(linhas.filter((_, k) => k !== i))}
                      className="grid size-8 place-items-center rounded-full text-texto-suave hover:bg-texto/8"
                    >
                      <Trash2 aria-hidden className="size-4" />
                    </button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
      {previa.isError && <p className="text-sm text-perigo">{mensagemDeErro(previa.error)}</p>}
      {erro && (
        <p role="alert" className="text-sm text-perigo">
          {erro}
        </p>
      )}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p aria-live="polite" className="text-sm text-texto-suave">
          {previa.isFetching
            ? "Conferindo as linhas…"
            : comErro > 0
              ? `${comErro} ${comErro === 1 ? "linha precisa" : "linhas precisam"} de correção: escolha a pessoa sugerida ou remova a linha.`
              : "Tudo certo. Ou grava tudo, ou nada."}
        </p>
        <div className="flex gap-2">
          <Botao variante="fantasma" onClick={() => setLinhas(null)}>
            Voltar ao texto
          </Botao>
          <Botao onClick={() => void gravar()} disabled={!tudoCerto || previa.isFetching} carregando={gravando}>
            Gravar {linhas.length} {linhas.length === 1 ? "linha" : "linhas"}
          </Botao>
        </div>
      </div>
    </div>
  );
}
