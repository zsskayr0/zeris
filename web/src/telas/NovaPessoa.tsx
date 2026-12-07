import { Dialogo } from "@/componentes/ui/dialogo";

/** Novo cadastro e readmissão (ZERIS-FRONTEND §3.3). */
export function NovaPessoa({ aberto, aoFechar }: { aberto: boolean; aoFechar: () => void }) {
  return (
    <Dialogo aberto={aberto} aoFechar={aoFechar} titulo="Nova pessoa">
      <p className="text-texto-suave">Em construção.</p>
    </Dialogo>
  );
}
