// Captura no celular (F1, fatia 3; ZERIS-FRONTEND §6.1): fotos e arquivos que chegam pelo Compartilhar → ZERIS, pelo
// atalho "Atestado" ou pela câmera. As páginas ficam só na memória desta tela; o que veio do compartilhamento é apagado
// do aparelho quando a pessoa descarta (ou depois do envio). Nenhum dado da API é guardado (ADR 0014).
import { useNavigate, useSearch } from "@tanstack/react-router";
import { Camera, FileText, ImagePlus, Trash2, X } from "lucide-react";
import { useEffect, useState } from "react";
import { AreaArquivo } from "@/componentes/ui/arquivo";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { apagarCompartilhado, idValido, lerCompartilhado } from "@/lib/compartilhado";
import { cn } from "@/lib/utils";

export const TIPOS_CAPTURA = [
  "image/jpeg",
  "image/png",
  "image/webp",
  "image/heic",
  "image/heif",
  "application/pdf",
  "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
].join(",");

/** Uma página da captura: o arquivo e de onde veio (a câmera do ZERIS não deixa cópia em lugar nenhum). */
export type Pagina = { id: string; arquivo: File; origem: "camera" | "arquivo" | "compartilhado" };

let sequencia = 0;
const novaPagina = (arquivo: File, origem: Pagina["origem"]): Pagina => ({ id: `p${++sequencia}`, arquivo, origem });

/** Miniatura de imagem por URL de objeto (liberada ao sair); PDF, DOCX e HEIC sem decodificador mostram o ícone. */
function Miniatura({ arquivo }: { arquivo: File }) {
  const [url, setUrl] = useState<string | null>(null);
  const [falhou, setFalhou] = useState(false);
  useEffect(() => {
    if (!arquivo.type.startsWith("image/") || typeof URL.createObjectURL !== "function") return;
    const u = URL.createObjectURL(arquivo);
    setUrl(u);
    return () => URL.revokeObjectURL(u);
  }, [arquivo]);
  if (url && !falhou) return <img src={url} alt="" onError={() => setFalhou(true)} className="size-full object-cover" />;
  return (
    <span className="grid size-full place-items-center bg-texto/6 text-texto-suave">
      <FileText aria-hidden className="size-8" strokeWidth={1.5} />
    </span>
  );
}

function ListaPaginas({ paginas, aoRemover }: { paginas: Pagina[]; aoRemover: (id: string) => void }) {
  return (
    <ol aria-label="Páginas" className="grid grid-cols-3 gap-3 sm:grid-cols-4">
      {paginas.map((p, i) => (
        <li key={p.id} className="relative flex flex-col gap-1">
          <span className="aspect-3/4 overflow-hidden rounded-xl bg-superficie ring-1 ring-borda">
            <Miniatura arquivo={p.arquivo} />
          </span>
          <span className="truncate text-xs text-texto-suave">
            {i + 1}. {p.arquivo.name}
          </span>
          <button
            type="button"
            aria-label={`Tirar a página ${i + 1}`}
            onClick={() => aoRemover(p.id)}
            className="absolute top-1.5 right-1.5 grid size-8 place-items-center rounded-full bg-fundo/80 text-texto backdrop-blur-sm transition-colors hover:bg-fundo"
          >
            <X aria-hidden className="size-4" />
          </button>
        </li>
      ))}
    </ol>
  );
}

export function TelaCapturar() {
  const { compartilhado, modo } = useSearch({ from: "/app/capturar" });
  const navigate = useNavigate({ from: "/capturar" });
  const [paginas, setPaginas] = useState<Pagina[]>([]);
  const [lendo, setLendo] = useState(idValido(compartilhado));
  const [nadaChegou, setNadaChegou] = useState(compartilhado === "vazio");

  // Pega o que o service worker guardou. Se o id não existe mais (já enviado, descartado ou varrido), diz isso.
  useEffect(() => {
    if (!idValido(compartilhado)) return;
    let vivo = true;
    lerCompartilhado(compartilhado)
      .then((arquivos) => {
        if (!vivo) return;
        setPaginas((ps) => [...ps, ...arquivos.map((a) => novaPagina(a, "compartilhado"))]);
        setNadaChegou(arquivos.length === 0);
      })
      .catch(() => vivo && setNadaChegou(true))
      .finally(() => vivo && setLendo(false));
    return () => {
      vivo = false;
    };
  }, [compartilhado]);

  const acrescentar = (origem: Pagina["origem"]) => (arquivo: File) => setPaginas((ps) => [...ps, novaPagina(arquivo, origem)]);
  const remover = (id: string) => setPaginas((ps) => ps.filter((p) => p.id !== id));

  async function descartar() {
    await apagarCompartilhado(compartilhado).catch(() => undefined);
    setPaginas([]);
    setNadaChegou(false);
    void navigate({ search: (s) => ({ ...s, compartilhado: undefined }), replace: true });
  }

  const soDaCamera = paginas.some((p) => p.origem === "camera");
  const titulo = modo === "atestado" ? "Atestado" : "Enviar documento";

  return (
    <div className="mx-auto flex max-w-2xl flex-col gap-5">
      <div className="flex flex-col gap-1">
        <h1 className="text-3xl font-bold tracking-tight">{titulo}</h1>
        <p className="text-texto-suave">
          {paginas.length === 0 ? "Tire uma foto ou escolha o arquivo." : `${paginas.length} ${paginas.length === 1 ? "página" : "páginas"}`}
        </p>
      </div>

      {nadaChegou && (
        <Aviso tom="aviso" titulo="Nada chegou do compartilhamento">
          O arquivo já foi enviado, descartado ou não veio. Tire a foto de novo ou escolha o arquivo.
        </Aviso>
      )}

      {lendo ? (
        <div aria-busy="true" aria-label="Abrindo o que foi compartilhado" className="h-40 animate-pulse rounded-2xl bg-texto/6" />
      ) : paginas.length === 0 ? (
        <div className="flex flex-col gap-3">
          <AreaArquivo
            accept={TIPOS_CAPTURA}
            captura="environment"
            variante="primaria"
            rotuloBotao="Tirar foto"
            icone={Camera}
            recusa="Esse tipo de arquivo não é aceito."
            textoArraste="Fotografe o documento com a câmera"
            textoSoltar="Solte para usar este arquivo."
            aoEscolher={acrescentar("camera")}
          />
          <AreaArquivo
            accept={TIPOS_CAPTURA}
            multiplo
            compacto
            rotuloBotao="Escolher arquivo"
            icone={ImagePlus}
            recusa="Esse tipo de arquivo não é aceito."
            dica="Foto, PDF ou DOCX"
            aoEscolher={acrescentar("arquivo")}
          />
        </div>
      ) : (
        <>
          <ListaPaginas paginas={paginas} aoRemover={remover} />
          <div className={cn("flex flex-wrap items-start gap-2")}>
            <AreaArquivo
              accept={TIPOS_CAPTURA}
              captura="environment"
              compacto
              rotuloBotao="+ página"
              icone={Camera}
              recusa="Esse tipo de arquivo não é aceito."
              aoEscolher={acrescentar("camera")}
            />
            <Botao tamanho="pequeno" variante="fantasma" onClick={() => void descartar()}>
              <Trash2 aria-hidden className="size-4" />
              Descartar
            </Botao>
          </div>
          {soDaCamera && <p className="text-sm text-texto-fraco">Esta foto ainda não está salva em lugar nenhum.</p>}
        </>
      )}
    </div>
  );
}
