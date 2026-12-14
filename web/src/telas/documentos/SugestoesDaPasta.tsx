// "Aceitar sugestões": primeiro a prévia da pasta (nada gravado), a pessoa desmarca o que não quer e aceita. O servidor
// aplica a própria sugestão; o lote pode ser desfeito. Nada é confirmado sozinho.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import type { ResultadoItem } from "@/api/documentos";
import { aceitarSugestoes, consultaSugestoesDaPasta } from "@/api/importarDocumentos";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { Dialogo } from "@/componentes/ui/dialogo";
import { mensagemDeErro } from "@/lib/erros";

export function SugestoesDaPasta({ pasta, aoFechar, aoAplicar }: { pasta: string | null; aoFechar: () => void; aoAplicar: (r: ResultadoItem[]) => void }) {
  return (
    <Dialogo aberto={pasta !== null} aoFechar={aoFechar} titulo="Aceitar sugestões" descricao={pasta ?? undefined} className="md:w-2xl">
      {pasta !== null && <Conteudo pasta={pasta} aoFechar={aoFechar} aoAplicar={aoAplicar} />}
    </Dialogo>
  );
}

function Conteudo({ pasta, aoFechar, aoAplicar }: { pasta: string; aoFechar: () => void; aoAplicar: (r: ResultadoItem[]) => void }) {
  const qc = useQueryClient();
  const q = useQuery(consultaSugestoesDaPasta(pasta));
  const [fora, setFora] = useState<Set<string>>(() => new Set());
  const itens = q.data?.itens ?? [];
  const vao = itens.filter((i) => !fora.has(i.id));
  const aceitar = useMutation({
    mutationFn: () => aceitarSugestoes(vao.map((i) => ({ id: i.id, versao: i.versao }))),
    onSuccess: (r) => {
      void qc.invalidateQueries({ queryKey: ["documentos"] });
      aoAplicar(r);
      aoFechar();
    },
  });

  if (q.isError) return <Aviso tom="perigo">{mensagemDeErro(q.error)}</Aviso>;
  if (!q.data) return <div className="esqueleto h-32 rounded-2xl" />;
  const { sem_sugestao, truncado } = q.data;
  return (
    <div className="flex flex-col gap-4">
      {itens.length === 0 && <p className="text-texto-suave">Nenhuma sugestão nesta pasta.</p>}
      <ul aria-label="Sugestões" className="flex max-h-96 flex-col divide-y divide-borda overflow-y-auto">
        {itens.map((i) => (
          <li key={i.id} className="py-2">
            <label className="flex items-start gap-3">
              <input
                type="checkbox"
                className="mt-1 size-4 shrink-0 accent-primaria"
                checked={!fora.has(i.id)}
                onChange={(e) =>
                  setFora((f) => {
                    const n = new Set(f);
                    if (e.target.checked) n.delete(i.id);
                    else n.add(i.id);
                    return n;
                  })
                }
              />
              <span className="flex min-w-0 flex-col">
                <span className="truncate font-medium">{i.titulo}</span>
                <span className="text-sm text-texto-suave">
                  {i.pessoa_nome ?? "—"} · {i.categoria_nome ?? "—"}
                  {i.fica === "a_classificar" ? " · continua na fila" : ""}
                </span>
                {i.aviso && <span className="text-sm text-aviso">{i.aviso}</span>}
              </span>
            </label>
          </li>
        ))}
      </ul>
      {(sem_sugestao > 0 || truncado) && (
        <p className="text-sm text-texto-fraco">
          {[sem_sugestao > 0 && `${sem_sugestao} sem sugestão`, truncado && "há mais: repita depois de aceitar"].filter(Boolean).join(" · ")}
        </p>
      )}
      {aceitar.error && <Aviso tom="perigo">{mensagemDeErro(aceitar.error)}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao disabled={vao.length === 0} carregando={aceitar.isPending} onClick={() => aceitar.mutate()}>
          Aceitar {vao.length}
        </Botao>
      </div>
    </div>
  );
}
