import { CloudOff, type LucideIcon, ServerCrash, WifiOff } from "lucide-react";
import { formatarQuando } from "@/lib/formato";
import { type Conexao, useConexao, useHaTelaCheia } from "@/lib/conexao";

/** Mensagem curta e ícone de cada estado (ZERIS-FRONTEND §10): cada um diz o que a pessoa pode conferir. */
export function textoConexao(c: Conexao): { titulo: string; detalhe: string; Icone: LucideIcon } | null {
  switch (c.tipo) {
    case "ok":
      return null;
    case "sem_internet":
      return { titulo: "Sem internet neste aparelho.", detalhe: "Confira o Wi-Fi ou os dados móveis.", Icone: WifiOff };
    case "inacessivel":
      return {
        titulo: "Não foi possível chegar ao servidor.",
        detalhe: "Confira se o Tailscale está ligado neste aparelho.",
        Icone: CloudOff,
      };
    case "fora_do_ar":
      return {
        titulo: `O servidor está fora do ar desde ${formatarQuando(c.desde.toISOString())}.`,
        detalhe: "Tentando de novo a cada 15 segundos.",
        Icone: ServerCrash,
      };
  }
}

/** Faixa no topo que distingue sem internet, servidor inacessível e servidor fora do ar. */
export function FaixaConexao() {
  const conexao = useConexao();
  const telaCheia = useHaTelaCheia();
  const texto = telaCheia ? null : textoConexao(conexao);
  return (
    <div aria-live="polite">
      {texto && (
        <div role="status" className="flex items-start gap-3 bg-aviso-fundo px-4 py-2 text-texto">
          <texto.Icone aria-hidden className="mt-0.5 size-4 shrink-0 text-aviso" />
          <p>
            <span className="font-medium">{texto.titulo}</span> {texto.detalhe} Nada foi alterado.
          </p>
        </div>
      )}
    </div>
  );
}
