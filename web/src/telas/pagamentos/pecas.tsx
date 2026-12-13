// Peças comuns dos pagamentos (F3, fatia 1): comprovante enviado na hora e valor com sinal.
import { FileCheck2, Paperclip, X } from "lucide-react";
import { useState } from "react";
import { enviarArquivo } from "@/api/ficha";
import type { NovoArquivo } from "@/api/pagamentos";
import { formatarReais } from "@/componentes/pessoas/edicao";
import { AreaArquivo } from "@/componentes/ui/arquivo";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";

const ACEITOS = "application/pdf,image/jpeg,image/png,image/webp";

/** Comprovante opcional: os bytes vão para `/arquivos` na escolha; o servidor cria o documento ao gravar. */
export function Comprovante({ valor, aoMudar }: { valor: NovoArquivo | null; aoMudar: (a: NovoArquivo | null) => void }) {
  const [enviando, setEnviando] = useState(false);
  const [erro, setErro] = useState<string | null>(null);
  async function escolher(f: File) {
    setEnviando(true);
    setErro(null);
    try {
      const r = await enviarArquivo(f);
      aoMudar({ sha256: r.sha256, nome_original: f.name });
    } catch (x) {
      setErro(mensagemDeErro(x) ?? "Não foi possível enviar o arquivo.");
    } finally {
      setEnviando(false);
    }
  }
  if (valor)
    return (
      <div className="flex items-center gap-2 rounded-2xl bg-texto/4 py-1.5 pr-1.5 pl-3">
        <FileCheck2 aria-hidden className="size-4 shrink-0 text-sucesso" />
        <span className="min-w-0 flex-1 truncate text-sm">{valor.nome_original ?? "Comprovante"}</span>
        <Botao variante="fantasma" tamanho="pequeno" aria-label="Tirar o comprovante" onClick={() => aoMudar(null)}>
          <X aria-hidden className="size-4" />
        </Botao>
      </div>
    );
  return (
    <div className="flex flex-col gap-2">
      <AreaArquivo
        accept={ACEITOS}
        rotuloBotao={enviando ? "Enviando…" : "Anexar comprovante"}
        recusa="Use PDF, JPEG, PNG ou WebP."
        textoArraste="Arraste o comprovante para cá ou"
        textoSoltar="Solte para anexar."
        icone={Paperclip}
        compacto
        desativado={enviando}
        aoEscolher={(f) => void escolher(f)}
      />
      {erro && <Aviso tom="perigo">{erro}</Aviso>}
    </div>
  );
}

/** "R$ 150,00" ou "− R$ 20,00", em vermelho quando negativo. */
export function Valor({ centavos, riscado, className }: { centavos: number; riscado?: boolean; className?: string }) {
  return (
    <span className={cn("font-medium tabular-nums", centavos < 0 && "text-perigo", riscado && "text-texto-fraco line-through", className)}>
      {centavos < 0 ? `− ${formatarReais(-centavos)}` : formatarReais(centavos)}
    </span>
  );
}
