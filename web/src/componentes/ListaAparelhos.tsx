import { MonitorSmartphone } from "lucide-react";
import type { Aparelho } from "@/api/cliente";
import { Botao } from "@/componentes/ui/botao";
import { formatarDataHora, formatarQuando } from "@/lib/formato";

/** Aparelhos com sessão aberta, com o atual marcado. Serve para o Perfil e para Configurações › Usuários. */
export function ListaAparelhos({
  aparelhos,
  aoEncerrar,
  encerrando,
  rotuloAtual = "Sair deste aparelho",
}: {
  aparelhos: Aparelho[];
  aoEncerrar: (a: Aparelho) => void;
  encerrando: string | null;
  /** Rótulo do botão do aparelho atual; `null` esconde o botão nele. */
  rotuloAtual?: string | null;
}) {
  if (aparelhos.length === 0) return <p className="text-texto-suave">Nenhum aparelho conectado.</p>;
  return (
    <ul className="flex flex-col divide-y divide-borda">
      {aparelhos.map((a) => (
        <li key={a.id} className="anima-item flex flex-wrap items-center gap-3 py-2.5">
          <MonitorSmartphone aria-hidden className="size-4.5 shrink-0 text-primaria" strokeWidth={1.75} />
          <div className="flex min-w-48 flex-1 flex-col">
            <span className="flex flex-wrap items-center gap-x-2 font-medium">
              {a.dispositivo || "Aparelho sem nome"}
              {a.atual && (
                <span className="rounded-full bg-primaria-fundo px-2 text-sm font-medium whitespace-nowrap text-primaria">Este aparelho</span>
              )}
            </span>
            <span className="text-xs text-texto-fraco">
              Entrou em {formatarDataHora(a.criada_em)} · último uso {formatarQuando(a.ultimo_uso_em)}
            </span>
          </div>
          {!(a.atual && rotuloAtual === null) && (
            <Botao
              variante="secundaria"
              tamanho="pequeno"
              carregando={encerrando === a.id}
              disabled={encerrando !== null && encerrando !== a.id}
              onClick={() => aoEncerrar(a)}
              aria-label={a.atual ? undefined : `Encerrar ${a.dispositivo || "aparelho"}`}
            >
              {a.atual ? rotuloAtual : "Encerrar"}
            </Botao>
          )}
        </li>
      ))}
    </ul>
  );
}
