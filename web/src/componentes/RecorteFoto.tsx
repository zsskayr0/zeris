import { Minus, Plus, RotateCcw } from "lucide-react";
import { type CSSProperties, type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from "react";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { type Enquadramento, escala, limitar, recortar, ZOOM_MAXIMO } from "@/lib/foto";
import { cn } from "@/lib/utils";

const INICIO: Enquadramento = { zoom: 1, x: 0, y: 0 };
const PASSO_TECLA = 12;

/**
 * Recorte quadrado próprio: arrastar para enquadrar, zoom pela régua, pela roda, por pinça ou pelas teclas + e −.
 * O círculo mostra como a foto aparece no avatar; o envio é o quadrado inteiro (`recortar`, 512 px).
 */
export function RecorteFoto({
  arquivo,
  enviando,
  erro,
  aoConcluir,
  aoCancelar,
}: {
  arquivo: File;
  enviando: boolean;
  erro: string | null;
  aoConcluir: (foto: Blob) => void;
  aoCancelar: () => void;
}) {
  const [url, setUrl] = useState<string | null>(null);
  const [imagem, setImagem] = useState<HTMLImageElement | null>(null);
  const [falhou, setFalhou] = useState(false);
  const [e, setE] = useState<Enquadramento>(INICIO);
  const [arrastando, setArrastando] = useState(false);
  const [preparando, setPreparando] = useState(false);
  const [erroLocal, setErroLocal] = useState<string | null>(null);
  const moldura = useRef<HTMLDivElement>(null);
  const lado = useRef(0);
  const ponteiros = useRef(new Map<number, { x: number; y: number }>());

  useEffect(() => {
    const u = URL.createObjectURL(arquivo);
    setUrl(u);
    setImagem(null);
    setFalhou(false);
    setE(INICIO);
    return () => URL.revokeObjectURL(u);
  }, [arquivo]);

  // Tamanho da moldura (muda do celular para o computador e ao girar a tela).
  useEffect(() => {
    const el = moldura.current;
    if (!el) return;
    const medir = () => {
      lado.current = el.clientWidth;
      if (imagem) setE((atual) => limitar(atual, imagem.naturalWidth, imagem.naturalHeight, lado.current));
    };
    medir();
    const obs = typeof ResizeObserver === "function" ? new ResizeObserver(medir) : null;
    obs?.observe(el);
    return () => obs?.disconnect();
  }, [imagem]);

  function mudar(novo: Enquadramento) {
    if (!imagem) return;
    setE(limitar(novo, imagem.naturalWidth, imagem.naturalHeight, lado.current));
  }

  // Roda do mouse: o React registra `wheel` como passivo, e aqui é preciso impedir a rolagem da janela.
  useEffect(() => {
    const el = moldura.current;
    if (!el || !imagem) return;
    const rodar = (ev: WheelEvent) => {
      ev.preventDefault();
      setE((atual) =>
        limitar({ ...atual, zoom: atual.zoom * Math.exp(-ev.deltaY / 400) }, imagem.naturalWidth, imagem.naturalHeight, lado.current),
      );
    };
    el.addEventListener("wheel", rodar, { passive: false });
    return () => el.removeEventListener("wheel", rodar);
  }, [imagem]);

  function aoApertar(ev: PointerEvent<HTMLDivElement>) {
    if (!imagem) return;
    ev.currentTarget.setPointerCapture(ev.pointerId);
    ponteiros.current.set(ev.pointerId, { x: ev.clientX, y: ev.clientY });
    setArrastando(true);
  }

  function aoMover(ev: PointerEvent<HTMLDivElement>) {
    const p = ponteiros.current;
    const antes = p.get(ev.pointerId);
    if (!antes) return;
    const agora = { x: ev.clientX, y: ev.clientY };
    if (p.size >= 2) {
      // Pinça: o zoom acompanha a distância entre os dois dedos.
      const outro = [...p.entries()].find(([id]) => id !== ev.pointerId)![1];
      const d0 = Math.hypot(antes.x - outro.x, antes.y - outro.y);
      const d1 = Math.hypot(agora.x - outro.x, agora.y - outro.y);
      if (d0 > 0) mudar({ ...e, zoom: e.zoom * (d1 / d0) });
    } else {
      mudar({ ...e, x: e.x + agora.x - antes.x, y: e.y + agora.y - antes.y });
    }
    p.set(ev.pointerId, agora);
  }

  function aoSoltar(ev: PointerEvent<HTMLDivElement>) {
    ponteiros.current.delete(ev.pointerId);
    if (ponteiros.current.size === 0) setArrastando(false);
  }

  function aoTeclar(ev: KeyboardEvent<HTMLDivElement>) {
    const passos: Record<string, Partial<Enquadramento>> = {
      ArrowLeft: { x: e.x + PASSO_TECLA },
      ArrowRight: { x: e.x - PASSO_TECLA },
      ArrowUp: { y: e.y + PASSO_TECLA },
      ArrowDown: { y: e.y - PASSO_TECLA },
      "+": { zoom: e.zoom * 1.15 },
      "=": { zoom: e.zoom * 1.15 },
      "-": { zoom: e.zoom / 1.15 },
    };
    const passo = passos[ev.key];
    if (!passo) return;
    ev.preventDefault();
    mudar({ ...e, ...passo });
  }

  async function usar() {
    if (!imagem) return;
    setPreparando(true);
    setErroLocal(null);
    try {
      aoConcluir(await recortar(imagem, e, lado.current));
    } catch (falha) {
      setErroLocal(falha instanceof Error ? falha.message : "Não foi possível preparar a foto.");
    } finally {
      setPreparando(false);
    }
  }

  const s = imagem ? escala(imagem.naturalWidth, imagem.naturalHeight, lado.current, e.zoom) : 1;
  const estiloImagem = imagem
    ? ({
        width: imagem.naturalWidth * s,
        height: imagem.naturalHeight * s,
        transform: `translate(-50%, -50%) translate(${e.x}px, ${e.y}px)`,
      } satisfies CSSProperties)
    : undefined;
  const mensagem = falhou ? "Não foi possível abrir esta imagem. Tente uma foto JPEG, PNG ou WebP." : (erroLocal ?? erro);

  return (
    <div className="flex flex-col gap-5">
      <div
        ref={moldura}
        role="group"
        aria-label="Enquadramento da foto"
        aria-describedby="recorte-instrucoes"
        tabIndex={0}
        onPointerDown={aoApertar}
        onPointerMove={aoMover}
        onPointerUp={aoSoltar}
        onPointerCancel={aoSoltar}
        onKeyDown={aoTeclar}
        className={cn(
          "relative mx-auto aspect-square w-full max-w-80 touch-none overflow-hidden rounded-3xl bg-fundo select-none",
          "focus-visible:outline-2 focus-visible:outline-offset-3 focus-visible:outline-foco",
          imagem ? (arrastando ? "cursor-grabbing" : "cursor-grab") : "",
        )}
      >
        {url && !falhou && (
          <img
            src={url}
            alt=""
            draggable={false}
            onLoad={(ev) => {
              const img = ev.currentTarget;
              lado.current = moldura.current?.clientWidth ?? lado.current;
              setImagem(img);
              setE(limitar(INICIO, img.naturalWidth, img.naturalHeight, lado.current));
            }}
            onError={() => setFalhou(true)}
            style={estiloImagem}
            className={cn(
              "pointer-events-none absolute top-1/2 left-1/2 max-w-none",
              imagem ? "recorte-imagem" : "opacity-0",
              !arrastando && "recorte-suave",
            )}
          />
        )}
        <div aria-hidden className={cn("recorte-mascara pointer-events-none absolute inset-0", imagem && "recorte-mascara-visivel")} />
      </div>
      <p id="recorte-instrucoes" className="-mt-2 text-center text-xs text-texto-fraco">
        Arraste para enquadrar. O círculo é como a foto aparece.
      </p>

      <div className="flex items-center gap-3">
        <button
          type="button"
          aria-label="Afastar"
          disabled={!imagem || e.zoom <= 1}
          onClick={() => mudar({ ...e, zoom: e.zoom / 1.25 })}
          className="grid size-8 shrink-0 place-items-center rounded-full bg-texto/8 text-texto-suave transition-colors hover:bg-texto/14 hover:text-texto disabled:opacity-40"
        >
          <Minus aria-hidden className="size-4" />
        </button>
        <input
          type="range"
          aria-label="Zoom"
          min={1}
          max={ZOOM_MAXIMO}
          step={0.01}
          value={e.zoom}
          disabled={!imagem}
          onChange={(ev) => mudar({ ...e, zoom: Number(ev.target.value) })}
          style={{ "--progresso": `${((e.zoom - 1) / (ZOOM_MAXIMO - 1)) * 100}%` } as CSSProperties}
          className="regua flex-1"
        />
        <button
          type="button"
          aria-label="Aproximar"
          disabled={!imagem || e.zoom >= ZOOM_MAXIMO}
          onClick={() => mudar({ ...e, zoom: e.zoom * 1.25 })}
          className="grid size-8 shrink-0 place-items-center rounded-full bg-texto/8 text-texto-suave transition-colors hover:bg-texto/14 hover:text-texto disabled:opacity-40"
        >
          <Plus aria-hidden className="size-4" />
        </button>
        <button
          type="button"
          aria-label="Recomeçar o enquadramento"
          disabled={!imagem}
          onClick={() => mudar(INICIO)}
          className="grid size-8 shrink-0 place-items-center rounded-full text-texto-fraco transition-colors hover:bg-texto/8 hover:text-texto disabled:opacity-40"
        >
          <RotateCcw aria-hidden className="size-4" />
        </button>
      </div>

      <div aria-live="assertive" className="empty:hidden">
        {mensagem && <Aviso tom="perigo">{mensagem}</Aviso>}
      </div>

      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoCancelar}>
          Cancelar
        </Botao>
        <Botao onClick={usar} disabled={!imagem} carregando={preparando || enviando}>
          Usar foto
        </Botao>
      </div>
    </div>
  );
}
