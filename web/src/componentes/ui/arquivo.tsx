import { ImageUp } from "lucide-react";
import { type ComponentType, type DragEvent, type ReactNode, type Ref, useImperativeHandle, useRef, useState } from "react";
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
  captura,
  multiplo = false,
  compacto = false,
  soIcone = false,
  variante = "secundaria",
  controle,
  envolvente,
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
  /** Abre direto a câmera do aparelho (celular), em vez da galeria. */
  captura?: "environment" | "user";
  /** Aceita vários arquivos de uma vez (`aoEscolher` é chamado para cada um). */
  multiplo?: boolean;
  /** Só o botão, sem a área de arrastar (ex.: "+ página"). */
  compacto?: boolean;
  /** Botão redondo só com o ícone (ex.: 📎 na linha da grade); `rotuloBotao` vira o nome acessível. */
  soIcone?: boolean;
  variante?: "primaria" | "secundaria";
  /** Dá a quem chama o `abrir()` do seletor (ex.: item de menu "Trocar foto"). */
  controle?: Ref<{ abrir: () => void }>;
  /** Sem botão nem área própria: os `children` viram a área de soltar (com o realce `classeSobre` durante o arrasto). */
  envolvente?: { className: string; classeSobre: string };
}) {
  const input = useRef<HTMLInputElement>(null);
  const [sobre, setSobre] = useState(false);
  const [recusado, setRecusado] = useState(false);
  const tipos = accept.split(",").map((t) => t.trim());
  useImperativeHandle(controle, () => ({ abrir: () => input.current?.click() }), []);

  function receber(arquivos: FileList | File[] | null | undefined) {
    const lista = [...(arquivos ?? [])].slice(0, multiplo ? undefined : 1);
    if (lista.length === 0) return;
    // MIME ou extensão (".xlsx"): há navegadores que mandam o tipo vazio para planilhas.
    const aceitos = lista.filter((a) => tipos.includes(a.type) || tipos.some((t) => t.startsWith(".") && a.name.toLowerCase().endsWith(t.toLowerCase())));
    setRecusado(aceitos.length < lista.length);
    for (const a of aceitos) aoEscolher(a);
  }

  function aoSoltar(e: DragEvent) {
    e.preventDefault();
    setSobre(false);
    if (!desativado) receber(e.dataTransfer.files);
  }

  const entrada = (
    <input
      ref={input}
      type="file"
      accept={accept}
      multiple={multiplo}
      capture={captura}
      hidden
      tabIndex={-1}
      data-testid="entrada-arquivo"
      onChange={(e) => {
        receber(e.target.files);
        e.target.value = ""; // escolher o mesmo arquivo de novo também dispara
      }}
    />
  );

  if (envolvente)
    return (
      <>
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
          className={cn(envolvente.className, sobre && envolvente.classeSobre)}
        >
          {children}
        </div>
        <span aria-live="polite" className="text-sm text-perigo empty:hidden">
          {recusado ? recusa : ""}
        </span>
        {entrada}
      </>
    );

  if (soIcone)
    return (
      <>
        <button
          type="button"
          aria-label={rotuloBotao}
          disabled={desativado}
          onClick={() => input.current?.click()}
          className="grid size-8 place-items-center rounded-full text-texto-suave transition-colors hover:bg-texto/8 hover:text-texto disabled:opacity-50"
        >
          <Icone aria-hidden className="size-4" />
        </button>
        {entrada}
      </>
    );

  if (compacto)
    return (
      <span className="inline-flex flex-col items-start gap-1">
        <Botao tamanho="pequeno" variante={variante} disabled={desativado} onClick={() => input.current?.click()}>
          <Icone aria-hidden className="size-4" />
          {rotuloBotao}
        </Botao>
        <span aria-live="polite" className="text-sm text-perigo empty:hidden">
          {recusado ? recusa : ""}
        </span>
        {entrada}
      </span>
    );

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
      <Botao tamanho="pequeno" variante={variante} disabled={desativado} onClick={() => input.current?.click()}>
        {rotuloBotao}
      </Botao>
      {dica && <p className="text-xs text-texto-fraco">{dica}</p>}
      <p aria-live="polite" className="text-sm text-perigo empty:hidden">
        {recusado ? recusa : ""}
      </p>
      {entrada}
    </div>
  );
}
