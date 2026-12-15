// O selo "Ajustado" e o que há por trás dele (D46): calculado × concedido, motivo, quem e quando; revogar pede motivo.
import { useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useRef, useState } from "react";
import { type ConcessaoAplicada, relerAposConcessao, revogarConcessao } from "@/api/concessoes";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { Dialogo } from "@/componentes/ui/dialogo";
import { formatarData } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";

export function SeloAjustado({ className }: { className?: string }) {
  return <span className={cn("rounded-full bg-info/15 px-1.5 text-xs font-semibold whitespace-nowrap text-info", className)}>Ajustado</span>;
}

/** Sem `aoRevogar` (quem não tem a permissão), só se lê. */
export function BlocoAjustado({
  calculado,
  concedido,
  concessoes,
  aoRevogar,
}: {
  calculado: ReactNode;
  concedido: ReactNode;
  concessoes: ConcessaoAplicada[];
  aoRevogar?: ((c: ConcessaoAplicada) => void) | undefined;
}) {
  return (
    <section aria-label="Ajustado" className="flex flex-col gap-1.5 rounded-xl bg-info/10 p-2.5">
      <div className="flex flex-wrap items-baseline justify-between gap-x-3">
        <SeloAjustado />
        <span className="tabular-nums">
          <span className="text-texto-suave">Calculado</span> {calculado} <span className="text-texto-suave">· Concedido</span>{" "}
          <span className="font-semibold">{concedido}</span>
        </span>
      </div>
      {concessoes.length > 0 && (
        <ul className="flex flex-col divide-y divide-borda">
          {concessoes.map((c) => (
            <li key={c.id} className="flex items-start justify-between gap-2 py-1.5">
              <span className="min-w-0">
                {c.texto}
                <span className="block text-xs text-texto-suave">
                  {c.motivo} · {c.por}, {formatarData(c.em.slice(0, 10))}
                </span>
              </span>
              {aoRevogar && (
                <Botao tamanho="pequeno" variante="fantasma" aria-label={`Revogar: ${c.texto}`} onClick={() => aoRevogar(c)}>
                  Revogar
                </Botao>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

export function DialogoRevogar({ alvo, aoFechar }: { alvo: ConcessaoAplicada | null; aoFechar: () => void }) {
  return (
    <Dialogo aberto={alvo !== null} aoFechar={aoFechar} titulo="Revogar" className="md:w-md">
      {alvo && <FormRevogar alvo={alvo} aoFechar={aoFechar} />}
    </Dialogo>
  );
}

function FormRevogar({ alvo, aoFechar }: { alvo: ConcessaoAplicada; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [motivo, setMotivo] = useState("");
  const [erro, setErro] = useState<{ motivo?: string; geral?: string }>({});
  const [enviando, setEnviando] = useState(false);
  const chave = useRef(crypto.randomUUID());
  async function enviar() {
    if (!motivo.trim()) return setErro({ motivo: "Informe o motivo." });
    setEnviando(true);
    try {
      await revogarConcessao(alvo.id, motivo.trim(), chave.current);
      relerAposConcessao(qc);
      avisar("Revogado.");
      aoFechar();
    } catch (e) {
      setErro({ geral: mensagemDeErro(e) ?? "Não foi possível revogar." });
      chave.current = crypto.randomUUID();
    } finally {
      setEnviando(false);
    }
  }
  return (
    <form
      noValidate
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        void enviar();
      }}
    >
      <p>{alvo.texto}</p>
      <Campo rotulo="Motivo" autoComplete="off" data-autofocus value={motivo} onChange={(e) => setMotivo(e.target.value)} erro={erro.motivo} />
      {erro.geral && <Aviso tom="perigo">{erro.geral}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao type="submit" carregando={enviando}>
          Revogar
        </Botao>
      </div>
    </form>
  );
}
