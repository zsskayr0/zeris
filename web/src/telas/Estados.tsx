import { type ErrorComponentProps, Link, useRouter } from "@tanstack/react-router";
import { ErroDeRede } from "@/api/cliente";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";

export function Carregando() {
  return (
    <p role="status" className="px-4 py-6 text-texto-suave">
      Carregando…
    </p>
  );
}

export function ErroDeRota({ error }: ErrorComponentProps) {
  const router = useRouter();
  const rede = error instanceof ErroDeRede;
  return (
    <div className="mx-auto flex max-w-lg flex-col gap-4 px-4 py-10">
      <Aviso tom="perigo" titulo={rede ? "Não foi possível falar com o servidor." : "Algo deu errado ao abrir esta tela."}>
        <p>{rede ? "Confira a internet e o Tailscale. Nada foi alterado." : error instanceof Error ? error.message : String(error)}</p>
      </Aviso>
      <div>
        <Botao variante="secundaria" onClick={() => void router.invalidate()}>
          Tentar de novo
        </Botao>
      </div>
    </div>
  );
}

export function NaoEncontrada() {
  return (
    <div className="mx-auto flex max-w-lg flex-col gap-3 px-4 py-10">
      <h1 className="font-display text-3xl font-bold tracking-tight">Página não encontrada</h1>
      <p className="text-texto-suave">O endereço não existe ou mudou.</p>
      <Link to="/" className="text-primaria underline underline-offset-2">
        Ir para o Início
      </Link>
    </div>
  );
}
