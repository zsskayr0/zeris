// Peças comuns às abas do perfil (F1, fatias 1 e 1b).
import { useQueryClient } from "@tanstack/react-query";
import { Eye, Plus, Trash2 } from "lucide-react";
import { type ReactNode, useState } from "react";
import { chavesPessoas } from "@/api/pessoas";
import { Linha } from "@/componentes/pessoas/edicao";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Dialogo } from "@/componentes/ui/dialogo";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";

/** Cartão de seção com título pequeno; a lista rótulo/valor vai dentro. */
export function Bloco({
  titulo,
  children,
  className,
  acao,
}: {
  titulo: string;
  children: ReactNode;
  className?: string;
  /** Botão no canto do título ("Adicionar"). */
  acao?: ReactNode;
}) {
  return (
    <section className={cn("anima-item rounded-3xl bg-superficie px-5 py-4 shadow-suave", className)}>
      <div className="mb-1 flex min-h-8 items-center justify-between gap-3">
        <h2 className="text-xs font-semibold tracking-wide text-texto-fraco uppercase">{titulo}</h2>
        {acao}
      </div>
      <dl className="flex flex-col">{children}</dl>
    </section>
  );
}

/** Quem não vê a classe recebe `null` do servidor: a tela diz que é falta de acesso, não dado vazio. */
export function SemAcesso({ rotulo }: { rotulo: string }) {
  return (
    <Linha rotulo={rotulo}>
      <span className="text-sm text-texto-fraco">Sem acesso</span>
    </Linha>
  );
}

export function BotaoAdicionar({ children, onClick }: { children: ReactNode; onClick: () => void }) {
  return (
    <Botao variante="fantasma" tamanho="pequeno" onClick={onClick}>
      <Plus aria-hidden className="size-4" />
      {children}
    </Botao>
  );
}

/** "Revelar": pede o valor ao servidor, que registra o acesso (ADR 0013). Mostra o erro no lugar. */
export function Revelar<T>({ rotulo, pedir, aoRevelar }: { rotulo: string; pedir: () => Promise<T>; aoRevelar: (v: T) => void }) {
  const [erro, setErro] = useState<string | null>(null);
  const [pedindo, setPedindo] = useState(false);
  return (
    <span className="inline-flex flex-col items-start">
      <Botao
        variante="fantasma"
        tamanho="pequeno"
        carregando={pedindo}
        onClick={() => {
          setErro(null);
          setPedindo(true);
          pedir()
            .then(aoRevelar)
            .catch((e: unknown) => setErro(mensagemDeErro(e)))
            .finally(() => setPedindo(false));
        }}
      >
        <Eye aria-hidden className="size-4" />
        {rotulo}
      </Botao>
      {erro && (
        <p role="alert" className="text-sm text-perigo">
          {erro}
        </p>
      )}
    </span>
  );
}

export function Vazio({ children }: { children: ReactNode }) {
  return <p className="py-3 text-sm text-texto-fraco">{children}</p>;
}

/** Excluir com confirmação (sem `window.confirm`); depois relê o perfil. */
export function Excluir({
  rotulo,
  titulo,
  descricao,
  pessoaId,
  excluir,
  sucesso,
  chaves = [],
}: {
  /** Nome acessível do botão: "Excluir contato Maria". */
  rotulo: string;
  titulo: string;
  descricao: ReactNode;
  pessoaId: string;
  excluir: () => Promise<unknown>;
  sucesso: string;
  chaves?: ReadonlyArray<readonly unknown[]>;
}) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [aberto, setAberto] = useState(false);
  const [salvando, setSalvando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  return (
    <>
      <button
        type="button"
        aria-label={rotulo}
        onClick={() => setAberto(true)}
        className="grid size-9 shrink-0 place-items-center rounded-lg text-texto-fraco transition-colors hover:bg-perigo-fundo hover:text-perigo"
      >
        <Trash2 aria-hidden className="size-4" />
      </button>
      <Dialogo aberto={aberto} aoFechar={() => setAberto(false)} titulo={titulo} className="md:w-md">
        <div className="flex flex-col gap-4">
          <p className="text-texto-suave">{descricao}</p>
          {erro && <Aviso tom="perigo">{erro}</Aviso>}
          <div className="flex justify-end gap-2">
            <Botao variante="fantasma" onClick={() => setAberto(false)}>
              Cancelar
            </Botao>
            <Botao
              variante="perigo"
              carregando={salvando}
              onClick={() => {
                setSalvando(true);
                setErro(null);
                excluir()
                  .then(() => {
                    void qc.invalidateQueries({ queryKey: chavesPessoas.perfil(pessoaId) });
                    for (const c of chaves) void qc.invalidateQueries({ queryKey: c });
                    setAberto(false);
                    avisar(sucesso);
                  })
                  .catch((e: unknown) => setErro(mensagemDeErro(e)))
                  .finally(() => setSalvando(false));
              }}
            >
              Excluir
            </Botao>
          </div>
        </div>
      </Dialogo>
    </>
  );
}
