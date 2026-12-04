import { CloudOff, ServerCrash, WifiOff } from "lucide-react";
import { formatarQuando } from "@/lib/formato";
import { type Conexao, useConexao } from "@/lib/conexao";

export function textoConexao(c: Conexao): { titulo: string; detalhe: string } | null {
  switch (c.tipo) {
    case "ok":
      return null;
    case "sem_internet":
      return { titulo: "Sem internet neste aparelho.", detalhe: "Nada foi enviado. Confira o Wi-Fi ou os dados móveis." };
    case "inacessivel":
      return {
        titulo: "Não foi possível falar com o servidor.",
        detalhe: "Confira se o Tailscale está ligado neste aparelho.",
      };
    case "fora_do_ar":
      return {
        titulo: `O servidor está com problema desde ${formatarQuando(c.desde.toISOString())}.`,
        detalhe: "Os dados não são mostrados até ele voltar. Tentando de novo a cada 15 segundos.",
      };
  }
}

/** Faixa no topo que distingue sem internet, servidor inacessível e servidor fora do ar. */
export function FaixaConexao() {
  const conexao = useConexao();
  const texto = textoConexao(conexao);
  const Icone = conexao.tipo === "sem_internet" ? WifiOff : conexao.tipo === "inacessivel" ? CloudOff : ServerCrash;
  return (
    <div aria-live="polite">
      {texto && (
        <div role="status" className="flex items-start gap-3 bg-aviso-fundo px-4 py-2 text-texto">
          <Icone aria-hidden className="mt-0.5 size-4 shrink-0 text-aviso" />
          <p>
            <span className="font-medium">{texto.titulo}</span> {texto.detalhe}
          </p>
        </div>
      )}
    </div>
  );
}
