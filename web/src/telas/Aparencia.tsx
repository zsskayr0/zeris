import type { Tema } from "@/lib/preferencias";
import { usePreferencias } from "@/lib/usePreferencias";
import { Cartao } from "@/componentes/ui/cartao";
import { Segmentos } from "@/componentes/ui/segmentos";

const TEMAS: ReadonlyArray<{ valor: Tema; rotulo: string }> = [
  { valor: "escuro", rotulo: "Escuro" },
  { valor: "claro", rotulo: "Claro" },
  { valor: "sistema", rotulo: "Automático" },
];

/** Minha conta › Aparência: preferências visuais do perfil, aplicadas na hora. */
export function TelaAparencia() {
  const { preferencias, mudar } = usePreferencias();
  return (
    <div className="flex max-w-3xl flex-col gap-6">
      <h1 className="text-3xl font-bold tracking-tight">Aparência</h1>
      <Cartao titulo="Tema">
        <Segmentos rotulo="Tema" opcoes={TEMAS} valor={preferencias.tema} aoMudar={(tema) => mudar({ tema })} />
      </Cartao>
    </div>
  );
}
