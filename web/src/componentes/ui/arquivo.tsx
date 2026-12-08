import { ImageUp } from "lucide-react";
import { type ComponentType, type DragEvent, type ReactNode, useRef, useState } from "react";
import { Botao } from "@/componentes/ui/botao";
import { cn } from "@/lib/utils";

/**
 * Escolha de arquivo própria: área de arrastar e soltar mais um botão. É o ÚNICO lugar com `<input type="file">`
 * (exceção explícita em convencoes.test.ts): o input fica oculto e só abre o seletor de arquivos do sistema
 * operacional, que é do sistema e não uma sobreposição do navegador dentro da página. Nada nativo aparece.
 */
export function AreaArquivo({
  accept,
  rotuloBotao,
  recusa,
  dica,
  aoEscolher,
  desativado,
  children,
  textoArraste = "Arraste uma foto para cá ou",
  textoSoltar = "Solte para usar esta foto.",
  icone: Icone = ImageUp,
}: {
  /** Tipos MIME aceitos, separados por vírgula. Arquivos de outro tipo soltos na área são ignorados com aviso. */
  accept: string;
  rotuloBotao: string;
  /** Mensagem quando o arquivo solto não é de um tipo aceito. */
  recusa: string;
  /** Texto curto abaixo (formatos, tamanho). */
  dica?: ReactNode;
  aoEscolher: (arquivo: File) => void;
  desativado?: boolean;
  children?: ReactNode;
  /** Convite e texto durante o arrasto (padrão: foto). */
  textoArraste?: string;
  textoSoltar?: string;
  icone?: ComponentType<{ className?: string; strokeWidth?: number }>;
}) {
  const input = useRef<HTMLInputElement>(null);
  const [sobre, setSobre] = useState(false);
  const [recusado, setRecusado] = useState(false);
  const tipos = accept.split(",").map((t) => t.trim());

  function receber(arquivo: File | undefined) {
    if (!arquivo) return;
    const aceito = tipos.includes(arquivo.type);
    setRecusado(!aceito);
    if (aceito) aoEscolher(arquivo);
  }

  function aoSoltar(e: DragEvent) {
    e.preventDefault();
    setSobre(false);
    if (!desativado) receber(e.dataTransfer.files[0]);
  }

  return (
    <div
      onDragEnter={(e) => {
        e.preventDefault();
        if (!desativado) setSobre(true);
      }}
      onDragOver={(e) => e.preventDefault()}
      onDragLeave={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setSobre(false);
      }}
      onDrop={aoSoltar}
      className={cn(
        "flex flex-col items-center gap-3 rounded-2xl bg-texto/4 px-4 py-5 text-center ring-2 ring-transparent transition-all duration-200 ease-mola",
        sobre && "scale-101 bg-primaria-fundo ring-primaria",
      )}
    >
      <span
        aria-hidden
        className={cn(
          "grid size-11 place-items-center rounded-full bg-texto/8 text-texto-suave transition-transform duration-200 ease-mola",
          sobre && "-translate-y-0.5 scale-110 bg-primaria text-sobre-primaria",
        )}
      >
        <Icone className="size-5" strokeWidth={1.75} />
      </span>
      {children}
      <p className="text-sm text-texto-suave">{sobre ? textoSoltar : textoArraste}</p>
      <Botao tamanho="pequeno" variante="secundaria" disabled={desativado} onClick={() => input.current?.click()}>
        {rotuloBotao}
      </Botao>
      {dica && <p className="text-xs text-texto-fraco">{dica}</p>}
      <p aria-live="polite" className="text-sm text-perigo empty:hidden">
        {recusado ? recusa : ""}
      </p>
      <input
        ref={input}
        type="file"
        accept={accept}
        hidden
        tabIndex={-1}
        data-testid="entrada-arquivo"
        onChange={(e) => {
          receber(e.target.files?.[0]);
          e.target.value = ""; // escolher o mesmo arquivo de novo também dispara
        }}
      />
    </div>
  );
}
