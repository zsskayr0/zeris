// "Registrar troca" (F2, fatia 2): A cede o plantão do dia X para B e, se quiser, B cede o do dia Y para A. A prévia vem
// do servidor (simulação, sem gravar), com os avisos: B já está no plantão, dois plantões seguidos. Aviso nunca bloqueia
// (não presumimos regra de descanso); o que impede (A não está escalada em X) vem como erro.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowLeftRight, TriangleAlert } from "lucide-react";
import { useMemo, useRef, useState } from "react";
import { chavesCalendario, type PedidoTroca, type PessoaCalendario, registrarTroca, simularTroca } from "@/api/calendario";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Seletor } from "@/componentes/ui/seletor";
import type { DataIso } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { ddmm, diaSemanaCurto } from "@/telas/ocorrencias/entrada";

export function FormTroca({ pessoas, diaInicial, aoFechar }: { pessoas: PessoaCalendario[]; diaInicial: DataIso; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [a, setA] = useState("");
  const [diaX, setDiaX] = useState<DataIso | null>(diaInicial);
  const [b, setB] = useState("");
  const [devolve, setDevolve] = useState(false);
  const [diaY, setDiaY] = useState<DataIso | null>(null);
  const [obs, setObs] = useState("");
  const [tentou, setTentou] = useState(false);
  const chave = useRef(crypto.randomUUID());
  const nome = (id: string) => pessoas.find((p) => p.pessoa_id === id)?.nome ?? "?";
  const opcoes = useMemo(
    () => [{ valor: "", rotulo: "Escolha" }, ...[...pessoas].sort((x, y) => x.nome.localeCompare(y.nome, "pt-BR")).map((p) => ({ valor: p.pessoa_id, rotulo: p.nome }))],
    [pessoas],
  );
  const pedido: PedidoTroca | null =
    a && b && diaX && (!devolve || diaY) ? { pessoa_a: a, dia_x: diaX, pessoa_b: b, dia_y: devolve ? diaY : null, observacao: obs.trim() || null } : null;
  const previa = useQuery({
    queryKey: ["escala", "troca", "previa", pedido && { ...pedido, observacao: null }],
    queryFn: () => simularTroca(pedido!),
    enabled: !!pedido,
    retry: false,
  });
  const gravar = useMutation({
    mutationFn: () => registrarTroca(pedido!, chave.current),
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: chavesCalendario.todos });
      void qc.invalidateQueries({ queryKey: ["escala"] });
      avisar("Troca registrada.", "sucesso");
      aoFechar();
    },
  });

  return (
    <form
      noValidate
      aria-label="Registrar troca"
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        setTentou(true);
        if (pedido && previa.isSuccess) gravar.mutate();
      }}
    >
      <div className="grid gap-3 sm:grid-cols-2">
        <div className="flex flex-col gap-1.5">
          <span aria-hidden className="text-sm font-medium text-texto-suave">
            Quem cede o plantão
          </span>
          <Seletor rotulo="Quem cede o plantão" opcoes={opcoes} valor={a} aoMudar={setA} busca />
          {tentou && !a && <span className="text-sm text-perigo">Escolha quem cede.</span>}
        </div>
        <CampoData rotulo="Plantão do dia" valor={diaX} aoMudar={setDiaX} erro={tentou && !diaX ? "Informe o dia." : null} />
        <div className="flex flex-col gap-1.5">
          <span aria-hidden className="text-sm font-medium text-texto-suave">
            Quem assume
          </span>
          <Seletor rotulo="Quem assume" opcoes={opcoes} valor={b} aoMudar={setB} busca />
          {tentou && !b && <span className="text-sm text-perigo">Escolha quem assume.</span>}
        </div>
        <div className="flex flex-col gap-1.5">
          <span className="text-sm font-medium text-texto-suave">Em troca</span>
          <Botao
            type="button"
            variante={devolve ? "primaria" : "secundaria"}
            aria-pressed={devolve}
            className="h-11 rounded-xl"
            onClick={() => setDevolve((v) => !v)}
          >
            <ArrowLeftRight aria-hidden className="size-4" />
            {devolve ? "Devolve outro plantão" : "Só um plantão (sem volta)"}
          </Botao>
        </div>
        {devolve && (
          <CampoData
            rotulo={b ? `Plantão de ${nome(b)} que passa para ${a ? nome(a) : "quem cede"}` : "Plantão devolvido"}
            valor={diaY}
            aoMudar={setDiaY}
            erro={tentou && !diaY ? "Informe o dia." : null}
          />
        )}
      </div>
      <Campo rotulo="Observação (opcional)" autoComplete="off" value={obs} onChange={(e) => setObs(e.target.value)} />

      {pedido && (
        <section aria-label="Prévia da troca" className="flex flex-col gap-2 rounded-2xl bg-texto/4 p-4">
          {previa.isPending ? (
            <span className="esqueleto h-10 rounded-xl" />
          ) : previa.isError ? (
            <Aviso tom="perigo">{mensagemDeErro(previa.error)}</Aviso>
          ) : (
            <>
              <ul className="flex flex-col gap-1 text-sm">
                {previa.data.pernas.map((p) => (
                  <li key={p.dia + p.sai}>
                    <span className="font-medium">
                      {diaSemanaCurto(p.dia)}, {ddmm(p.dia)} · {p.equipe.codigo} {p.equipe.hora_inicio}–{p.equipe.hora_fim}:
                    </span>{" "}
                    sai {nome(p.sai)}, entra {nome(p.entra)}
                  </li>
                ))}
              </ul>
              {previa.data.avisos.map((a) => (
                <p key={a} className="flex items-start gap-2 text-sm text-aviso">
                  <TriangleAlert aria-hidden className="mt-0.5 size-4 shrink-0" />
                  {a}
                </p>
              ))}
            </>
          )}
        </section>
      )}
      {gravar.isError && <Aviso tom="perigo">{mensagemDeErro(gravar.error)}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao type="button" variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao type="submit" carregando={gravar.isPending} disabled={!!pedido && !previa.isSuccess}>
          Registrar troca
        </Botao>
      </div>
    </form>
  );
}
