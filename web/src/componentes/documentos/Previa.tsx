// Prévia de documento (ADR 0003, ZERIS-FRONTEND §6): o desenho roda em `previa.html`, num `iframe` com
// `sandbox="allow-scripts"` (origem opaca: sem cookie, sem API, sem acesso a esta página). Esta parte busca os bytes
// pela rota autenticada, entrega-os à prévia por mensagem e guarda os controles: página, girar, zoom e baixar.
import { useQuery } from "@tanstack/react-query";
import { ChevronLeft, ChevronRight, Download, FileQuestion, RotateCw, Scan, ZoomIn, ZoomOut } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { consultaArquivo, urlBaixar } from "@/api/documentos";
import { Botao, classeBotao } from "@/componentes/ui/botao";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { type DaPrevia, girar, lerDaPrevia, type ParaPrevia, podeGirar, proximoZoom, tipoDePrevia, type Vista, ZOOM_MAX, ZOOM_MIN } from "@/previa/protocolo";

/** Endereço da página da prévia (servida pelo próprio ZERIS, com CSP e `sandbox` próprios). */
export const URL_PREVIA = "/previa.html";

const VISTA_INICIAL: Vista = { pagina: 1, rotacao: 0, zoom: 1 };

function LinkBaixar({ href, nome, tamanho = "pequeno" }: { href: string; nome: string; tamanho?: "pequeno" | "normal" }) {
  return (
    <a href={href} download aria-label={`Baixar ${nome}`} className={classeBotao({ variante: "secundaria", tamanho })}>
      <Download aria-hidden className="size-4" />
      Baixar
    </a>
  );
}

/** Sem prévia (HEIC, tipo desconhecido, arquivo que não abriu): diz isso e oferece o arquivo. */
export function PreviaIndisponivel({ nome, href, motivo }: { nome: string; href: string; motivo?: string }) {
  return (
    <div role="status" className="flex h-full min-h-60 flex-col items-center justify-center gap-3 rounded-2xl bg-texto/4 p-6 text-center">
      <FileQuestion aria-hidden className="size-10 text-texto-fraco" strokeWidth={1.5} />
      <p className="font-semibold">Prévia indisponível</p>
      <p className="max-w-sm text-sm text-texto-suave">{motivo ?? "Este tipo de arquivo não tem prévia aqui. Baixe para abrir no aparelho."}</p>
      <LinkBaixar href={href} nome={nome} tamanho="normal" />
    </div>
  );
}

export function Previa({
  documentoId,
  versao,
  mime,
  nome,
  className,
}: {
  documentoId: string;
  versao?: number | null;
  /** O tipo que o servidor conferiu (versão do documento). */
  mime: string;
  /** Título ou nome original: nomeia a prévia e o botão de baixar. */
  nome: string;
  className?: string;
}) {
  const tipo = tipoDePrevia(mime);
  const baixar = urlBaixar(documentoId, versao);
  const arquivo = useQuery({ ...consultaArquivo(documentoId, versao), enabled: tipo !== "indisponivel" });
  const quadro = useRef<HTMLIFrameElement>(null);
  const [pronta, setPronta] = useState(false);
  const [paginas, setPaginas] = useState<number | null>(null);
  const [erro, setErro] = useState<DaPrevia & { tipo: "erro" } | null>(null);
  const [vista, setVista] = useState<Vista>(VISTA_INICIAL);
  const enviada = useRef<ArrayBuffer | null>(null);

  const enviar = (m: ParaPrevia, transferir?: Transferable[]) => quadro.current?.contentWindow?.postMessage(m, "*", transferir ?? []);

  // Só aceita mensagens do próprio quadro (a prévia roda código de terceiros sobre um arquivo não confiável).
  useEffect(() => {
    function ouvir(e: MessageEvent) {
      if (!quadro.current || e.source !== quadro.current.contentWindow) return;
      const m = lerDaPrevia(e.data);
      if (!m) return;
      if (m.tipo === "pronta") setPronta(true);
      else if (m.tipo === "aberta") setPaginas(m.paginas);
      else setErro(m);
    }
    window.addEventListener("message", ouvir);
    return () => window.removeEventListener("message", ouvir);
  }, []);

  // Pronta e com os bytes: entrega uma cópia (o cache fica com o original, para reabrir sem buscar de novo).
  useEffect(() => {
    const dados = arquivo.data;
    if (!pronta || !dados || enviada.current === dados.bytes) return;
    enviada.current = dados.bytes;
    const copia = dados.bytes.slice(0);
    // A vista atual vai junto; as mudanças seguintes, pelo efeito abaixo.
    enviar({ tipo: "abrir", bytes: copia, mime: dados.mime || mime, vista }, [copia]);
  }, [pronta, arquivo.data]);

  useEffect(() => {
    if (paginas !== null) enviar({ tipo: "vista", vista });
  }, [vista, paginas]);

  if (tipo === "indisponivel") return <PreviaIndisponivel nome={nome} href={baixar} />;
  if (arquivo.isError) return <PreviaIndisponivel nome={nome} href={baixar} motivo={mensagemDeErro(arquivo.error) ?? undefined} />;
  if (erro)
    return (
      <PreviaIndisponivel
        nome={nome}
        href={baixar}
        motivo={erro.motivo === "formato" ? "Este tipo de arquivo não tem prévia aqui. Baixe para abrir no aparelho." : "O arquivo não abriu na prévia (pode estar danificado). Baixe para conferir."}
      />
    );

  const carregando = paginas === null;
  const total = paginas ?? 1;
  const mudar = (v: Partial<Vista>) => setVista((x) => ({ ...x, ...v }));

  return (
    <section aria-label={`Prévia de ${nome}`} className={cn("flex min-h-0 flex-col gap-2", className)}>
      <div role="toolbar" aria-label="Controles da prévia" className="flex flex-wrap items-center gap-1">
        {total > 1 && (
          <span className="flex items-center gap-1">
            <Botao variante="fantasma" tamanho="pequeno" aria-label="Página anterior" disabled={vista.pagina <= 1} onClick={() => mudar({ pagina: vista.pagina - 1 })}>
              <ChevronLeft aria-hidden className="size-4" />
            </Botao>
            <span aria-live="polite" className="min-w-16 text-center text-sm text-texto-suave tabular-nums">
              pág. {vista.pagina}/{total}
            </span>
            <Botao variante="fantasma" tamanho="pequeno" aria-label="Próxima página" disabled={vista.pagina >= total} onClick={() => mudar({ pagina: vista.pagina + 1 })}>
              <ChevronRight aria-hidden className="size-4" />
            </Botao>
          </span>
        )}
        {podeGirar(tipo) && (
          <Botao variante="fantasma" tamanho="pequeno" aria-label="Girar 90°" disabled={carregando} onClick={() => mudar({ rotacao: girar(vista.rotacao) })}>
            <RotateCw aria-hidden className="size-4" />
            <span className="max-sm:hidden">Girar</span>
          </Botao>
        )}
        <span className="flex items-center gap-1">
          <Botao variante="fantasma" tamanho="pequeno" aria-label="Diminuir" disabled={carregando || vista.zoom <= ZOOM_MIN} onClick={() => mudar({ zoom: proximoZoom(vista.zoom, -1) })}>
            <ZoomOut aria-hidden className="size-4" />
          </Botao>
          <span aria-live="polite" className="min-w-12 text-center text-sm text-texto-suave tabular-nums">
            {Math.round(vista.zoom * 100)}%
          </span>
          <Botao variante="fantasma" tamanho="pequeno" aria-label="Aumentar" disabled={carregando || vista.zoom >= ZOOM_MAX} onClick={() => mudar({ zoom: proximoZoom(vista.zoom, 1) })}>
            <ZoomIn aria-hidden className="size-4" />
          </Botao>
          {vista.zoom !== 1 && (
            <Botao variante="fantasma" tamanho="pequeno" aria-label="Ver a folha inteira" onClick={() => mudar({ zoom: 1 })}>
              <Scan aria-hidden className="size-4" />
            </Botao>
          )}
        </span>
        <span className="ml-auto">
          <LinkBaixar href={baixar} nome={nome} />
        </span>
      </div>
      <div className="relative min-h-0 flex-1 overflow-hidden rounded-2xl bg-texto/4">
        {carregando && (
          <div aria-busy className="absolute inset-0 grid place-items-center">
            <span className="esqueleto h-4/5 w-3/5 rounded-lg" />
            <span className="sr-only">Carregando a prévia…</span>
          </div>
        )}
        <iframe
          ref={quadro}
          src={URL_PREVIA}
          sandbox="allow-scripts"
          referrerPolicy="no-referrer"
          aria-label={`Documento: ${nome}`}
          className={cn("size-full border-0 scheme-normal", carregando && "opacity-0")}
        />
      </div>
    </section>
  );
}
