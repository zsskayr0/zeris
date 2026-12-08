import { useQueryClient } from "@tanstack/react-query";
import { type ErrorComponentProps, Link, useRouter } from "@tanstack/react-router";
import { useEffect, useRef } from "react";
import { ErroApi, ErroDeRede } from "@/api/cliente";
import { textoConexao } from "@/componentes/FaixaConexao";
import { SeloMarca } from "@/componentes/marca/Marca";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { chaveConexao, useAnunciarTelaCheia, useConexao } from "@/lib/conexao";

export function Carregando() {
  return (
    <p role="status" className="px-4 py-6 text-texto-suave">
      Carregando…
    </p>
  );
}

/**
 * Espera de uma rota. Sem conexão a espera não acaba sozinha (a consulta fica parada até a rede voltar): em vez de
 * "Carregando…" para sempre, diz o que está acontecendo.
 */
export function CarregandoRota() {
  const conexao = useConexao();
  return conexao.tipo === "ok" ? <Carregando /> : <SemConexao />;
}

/**
 * Tela cheia de quem abre o ZERIS sem servidor (a casca da PWA abre sempre, ADR 0014 N1). Não mostra dado nenhum:
 * nada da API fica guardado no aparelho (D3). Quando a conexão volta, recarrega sozinha.
 */
export function SemConexao() {
  useAnunciarTelaCheia();
  const conexao = useConexao();
  const router = useRouter();
  const qc = useQueryClient();
  const anterior = useRef(conexao.tipo);
  useEffect(() => {
    if (anterior.current !== "ok" && conexao.tipo === "ok") void router.invalidate();
    anterior.current = conexao.tipo;
  }, [conexao.tipo, router]);

  const texto = textoConexao(conexao) ?? {
    titulo: "Não foi possível falar com o servidor.",
    detalhe: "Confira a internet e o Tailscale.",
    Icone: null,
  };
  return (
    <main id="conteudo" className="mx-auto flex min-h-dvh max-w-sm flex-col items-center justify-center gap-6 px-6 py-10 text-center">
      <SeloMarca className="size-14 rounded-2xl" />
      <div role="status" aria-live="polite" className="flex flex-col items-center gap-3">
        {texto.Icone && (
          <span className="grid size-12 place-items-center rounded-full bg-aviso-fundo text-aviso">
            <texto.Icone aria-hidden className="size-6" />
          </span>
        )}
        <h1 className="text-xl font-semibold tracking-tight">{texto.titulo}</h1>
        <p className="text-texto-suave">{texto.detalhe}</p>
      </div>
      <p className="text-sm text-texto-fraco">Os dados aparecem quando a conexão voltar. Nada fica guardado neste aparelho.</p>
      <Botao
        variante="secundaria"
        onClick={() => {
          void qc.refetchQueries({ queryKey: chaveConexao });
          void router.invalidate();
        }}
      >
        Tentar de novo
      </Botao>
    </main>
  );
}

export function ErroDeRota({ error }: ErrorComponentProps) {
  const router = useRouter();
  // Sem resposta, ou o proxy (`tailscale serve`) respondendo no lugar do ZERIS parado: é conexão, não erro da tela.
  const conexao = error instanceof ErroDeRede || (error instanceof ErroApi && [502, 503, 504].includes(error.status));
  if (conexao) return <SemConexao />;
  return (
    <div className="mx-auto flex max-w-lg flex-col gap-4 px-4 py-10">
      <Aviso tom="perigo" titulo="Algo deu errado ao abrir esta tela.">
        <p>{error instanceof Error ? error.message : String(error)}</p>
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
      <h1 className="text-3xl font-bold tracking-tight">Página não encontrada</h1>
      <p className="text-texto-suave">O endereço não existe ou mudou.</p>
      <Link to="/" className="text-primaria underline underline-offset-2">
        Ir para o Início
      </Link>
    </div>
  );
}
