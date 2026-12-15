// Configurações › Rubricas da folha (D44): rótulo, código e ordem das colunas da Folha do mês. As colunas são as que o
// servidor calcula; aqui não se cria nem apaga.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowDown, ArrowUp } from "lucide-react";
import { useState } from "react";
import { eErroApi } from "@/api/cliente";
import { chavesFolha, type ColunaFolha, consultaRubricas, type RubricasFolha, salvarRubricas } from "@/api/folha";
import { Cabecalho, Secao } from "@/componentes/config/pecas";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { mensagemDeErro } from "@/lib/erros";

export function TelaRubricas() {
  const q = useQuery(consultaRubricas);
  return (
    <div className="flex flex-col gap-6">
      <Cabecalho titulo="Rubricas da folha" />
      {q.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(q.error)}</Aviso>
      ) : !q.data ? (
        <div className="esqueleto h-60 rounded-2xl" />
      ) : (
        // Versão nova (salva aqui ou por outra pessoa) recomeça o formulário.
        <Editor key={q.data.versao} atual={q.data} />
      )}
    </div>
  );
}

function Editor({ atual }: { atual: RubricasFolha }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [colunas, setColunas] = useState(() => atual.colunas.map((c) => ({ ...c, codigo: c.codigo ?? "" })));
  const [tentou, setTentou] = useState(false);
  const salvar = useMutation({
    mutationFn: (novas: ColunaFolha[]) => salvarRubricas({ versao: atual.versao, colunas: novas }),
    onSuccess: (r) => {
      qc.setQueryData(consultaRubricas.queryKey, r);
      // Os cabeçalhos da folha vêm daqui.
      void qc.invalidateQueries({ queryKey: chavesFolha.todos });
      avisar("Rubricas salvas.");
    },
    onError: (e) => {
      avisar(mensagemDeErro(e) ?? "Não foi possível salvar.", "perigo");
      if (eErroApi(e, 409)) void qc.invalidateQueries({ queryKey: chavesFolha.rubricas });
    },
  });
  const mudar = (i: number, campo: "rotulo" | "codigo", v: string) => setColunas((cs) => cs.map((c, j) => (j === i ? { ...c, [campo]: v } : c)));
  const mover = (i: number, passo: -1 | 1) =>
    setColunas((cs) => {
      const n = [...cs];
      [n[i], n[i + passo]] = [n[i + passo]!, n[i]!];
      return n;
    });

  return (
    <form
      noValidate
      className="flex flex-col gap-3"
      onSubmit={(e) => {
        e.preventDefault();
        setTentou(true);
        if (colunas.some((c) => !c.rotulo.trim())) return;
        salvar.mutate(colunas.map((c) => ({ medida: c.medida, rotulo: c.rotulo.trim(), codigo: c.codigo.trim() || null })));
      }}
    >
      <Secao titulo="Colunas da folha">
        <ol aria-label="Colunas da folha" className="divide-y divide-borda">
          {colunas.map((c, i) => {
            const nome = c.rotulo.trim() || `coluna ${i + 1}`;
            return (
              <li key={c.medida} className="flex items-end gap-2 px-3 py-2.5">
                <div className="w-24 shrink-0">
                  <Campo rotulo="Código" aria-label={`Código de ${nome}`} value={c.codigo} maxLength={20} onChange={(e) => mudar(i, "codigo", e.target.value)} className="w-full" />
                </div>
                <div className="min-w-0 flex-1">
                  <Campo
                    rotulo="Rótulo"
                    aria-label={`Rótulo da coluna ${i + 1}`}
                    value={c.rotulo}
                    maxLength={60}
                    onChange={(e) => mudar(i, "rotulo", e.target.value)}
                    erro={tentou && !c.rotulo.trim() ? "Informe o rótulo." : undefined}
                    className="w-full"
                  />
                </div>
                <Botao type="button" tamanho="pequeno" variante="fantasma" aria-label={`Subir ${nome}`} disabled={i === 0} onClick={() => mover(i, -1)}>
                  <ArrowUp aria-hidden className="size-4" />
                </Botao>
                <Botao type="button" tamanho="pequeno" variante="fantasma" aria-label={`Descer ${nome}`} disabled={i === colunas.length - 1} onClick={() => mover(i, 1)}>
                  <ArrowDown aria-hidden className="size-4" />
                </Botao>
              </li>
            );
          })}
        </ol>
      </Secao>
      <Botao type="submit" carregando={salvar.isPending} className="self-end">
        Salvar
      </Botao>
    </form>
  );
}
