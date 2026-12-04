import { Copy, MessageCircle, Share2 } from "lucide-react";
import { useId, useRef, useState } from "react";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { formatarDataHora } from "@/lib/formato";

/** Celular com folha de compartilhamento; no desktop o WhatsApp Web atende melhor (D23). */
function temFolhaDeCompartilhar(): boolean {
  return typeof navigator.share === "function" && globalThis.matchMedia?.("(pointer: coarse)").matches === true;
}

/**
 * Link de convite ou de redefinição recém-gerado. O servidor só o devolve uma vez (o token não é guardado),
 * então a tela diz isso e oferece copiar e compartilhar.
 */
export function LinkCompartilhavel({ link, expiraEm, mensagem }: { link: string; expiraEm: string; mensagem: string }) {
  const id = useId();
  const campo = useRef<HTMLInputElement>(null);
  const [situacao, setSituacao] = useState<string | null>(null);
  const texto = `${mensagem}\n${link}`;

  async function copiar() {
    try {
      await navigator.clipboard.writeText(link);
      setSituacao("Link copiado.");
    } catch {
      campo.current?.select();
      setSituacao("Não deu para copiar sozinho. O link está selecionado: use Ctrl+C.");
    }
  }

  async function compartilhar() {
    try {
      await navigator.share({ text: texto });
    } catch (e) {
      if (!(e instanceof DOMException && e.name === "AbortError")) await copiar();
    }
  }

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-col gap-1.5">
        <label htmlFor={id} className="text-sm font-semibold">
          Link
        </label>
        <input
          ref={campo}
          id={id}
          readOnly
          value={link}
          onFocus={(e) => e.currentTarget.select()}
          className="h-11 rounded-lg border border-borda-controle bg-campo px-3 font-mono text-sm text-texto"
        />
      </div>
      <div className="flex flex-wrap gap-2">
        <Botao variante="secundaria" onClick={() => void copiar()}>
          <Copy aria-hidden className="size-4" />
          Copiar
        </Botao>
        {temFolhaDeCompartilhar() ? (
          <Botao variante="secundaria" onClick={() => void compartilhar()}>
            <Share2 aria-hidden className="size-4" />
            Compartilhar
          </Botao>
        ) : (
          <a
            href={`https://wa.me/?text=${encodeURIComponent(texto)}`}
            target="_blank"
            rel="noopener noreferrer"
            className="inline-flex h-10 items-center gap-2 rounded-xl border border-borda-controle bg-superficie-elevada px-4 font-semibold text-texto hover:bg-superficie-forte"
          >
            <MessageCircle aria-hidden className="size-4" />
            Enviar pelo WhatsApp
          </a>
        )}
      </div>
      <p aria-live="polite" className="text-sm text-texto-suave">
        {situacao}
      </p>
      <Aviso tom="aviso">
        <p>
          Este link vale até {formatarDataHora(expiraEm)}, para uma pessoa só. Ele não aparece de novo depois que esta
          janela fechar.
        </p>
      </Aviso>
    </div>
  );
}
