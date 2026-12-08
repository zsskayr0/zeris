// Captura no celular (F1, fatia 3; ZERIS-FRONTEND §6.1): no máximo 3 decisões (pessoa, período, Salvar). Fotos e arquivos
// chegam pelo Compartilhar → ZERIS, pelo atalho "Atestado" ou pela câmera e ficam só na memória desta tela; o que veio do
// compartilhamento é apagado do aparelho depois do envio ou do descarte. Nenhum dado da API é guardado (ADR 0014).
// Estados honestos: "Enviando N%…", "Não enviado: sem conexão…", "Guardado ✓" e o selo de backup.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { Camera, CircleCheck, CloudOff, FileText, ImagePlus, RotateCw, ShieldAlert, ShieldCheck, Trash2, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { consultaEu } from "@/api/consultas";
import { ErroDeRede } from "@/api/cliente";
import {
  type AtestadoCriado,
  chavesFila,
  criarAClassificar,
  criarAtestado,
  enviarComProgresso,
  lerDocumento,
  type OrigemDocumento,
  type RefDuplicata,
} from "@/api/documentos";
import { EscolhaPessoa, usePessoasEscolhiveis } from "@/componentes/documentos/EscolhaPessoa";
import { AreaArquivo } from "@/componentes/ui/arquivo";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { CampoData } from "@/componentes/ui/data";
import { Segmentos } from "@/componentes/ui/segmentos";
import { apagarCompartilhado, idValido, lerCompartilhado } from "@/lib/compartilhado";
import { type DataIso, formatarDataCurta, hoje as hojeNaCasa, somarDias } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { dataSugerida } from "@/lib/exif";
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

/** Uma página da captura: o arquivo, de onde veio e, depois de enviado, o SHA-256 (reenviar não manda os bytes de novo). */
export type Pagina = { id: string; arquivo: File; origem: "camera" | "arquivo" | "compartilhado"; sha256?: string };

let sequencia = 0;
const novaPagina = (arquivo: File, origem: Pagina["origem"]): Pagina => ({ id: `p${++sequencia}`, arquivo, origem });

export type Periodo = "hoje" | "ontem" | "2" | "3" | "intervalo";
const PERIODOS = [
  { valor: "hoje", rotulo: "Hoje" },
  { valor: "ontem", rotulo: "Ontem" },
  { valor: "2", rotulo: "2 dias" },
  { valor: "3", rotulo: "3 dias" },
  { valor: "intervalo", rotulo: "De…até" },
] as const satisfies ReadonlyArray<{ valor: Periodo; rotulo: string }>;

/** O período em datas: "2 dias" e "3 dias" começam hoje (o dia do atestado). */
export function intervaloDoPeriodo(p: Periodo, hoje: DataIso, de: DataIso | null, ate: DataIso | null): { inicio: DataIso; fim: DataIso } | null {
  if (p === "hoje") return { inicio: hoje, fim: hoje };
  if (p === "ontem") return { inicio: somarDias(hoje, -1), fim: somarDias(hoje, -1) };
  if (p === "2" || p === "3") return { inicio: hoje, fim: somarDias(hoje, Number(p) - 1) };
  return de && ate && de <= ate ? { inicio: de, fim: ate } : null;
}

const curta = (d: DataIso) => formatarDataCurta(d).slice(0, 5);
const textoIntervalo = (i: { inicio: DataIso; fim: DataIso }) => (i.inicio === i.fim ? curta(i.inicio) : `${curta(i.inicio)} a ${curta(i.fim)}`);

/** "Afeta 2 plantões: 08/12 e 09/12" (só a contagem e as datas: nenhum valor de benefício). */
export function textoAfeta(a: AtestadoCriado["afeta"]): string {
  if (a.n === 0) return "Pela escala, não afeta nenhum dia de trabalho.";
  const tipos = new Set(a.dias.map((d) => d.tipo));
  const nome =
    tipos.size === 1 && tipos.has("plantao")
      ? a.n === 1 ? "plantão" : "plantões"
      : tipos.size === 1 && tipos.has("expediente")
        ? a.n === 1 ? "dia de expediente" : "dias de expediente"
        : a.n === 1 ? "dia de trabalho" : "dias de trabalho";
  const datas = a.dias.map((d) => curta(d.data));
  const lista = datas.length > 1 ? `${datas.slice(0, -1).join(", ")} e ${datas.at(-1)}` : datas[0];
  return `Afeta ${a.n} ${nome}: ${lista}.`;
}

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

function ListaPaginas({ paginas, aoRemover, travada }: { paginas: Pagina[]; aoRemover: (id: string) => void; travada: boolean }) {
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
          {!travada && (
            <button
              type="button"
              aria-label={`Tirar a página ${i + 1}`}
              onClick={() => aoRemover(p.id)}
              className="absolute top-1.5 right-1.5 grid size-8 place-items-center rounded-full bg-fundo/80 text-texto backdrop-blur-sm transition-colors hover:bg-fundo"
            >
              <X aria-hidden className="size-4" />
            </button>
          )}
        </li>
      ))}
    </ol>
  );
}

type Envio =
  | { fase: "editando" }
  | { fase: "enviando"; fracao: number }
  | { fase: "sem_conexao" }
  | { fase: "erro"; mensagem: string }
  | { fase: "guardado"; tipo: "atestado"; pessoa: string; intervalo: { inicio: DataIso; fim: DataIso }; resultado: AtestadoCriado }
  | { fase: "guardado"; tipo: "a_classificar"; documentoId: string; duplicatas: RefDuplicata[] };

/** Selo de backup do documento guardado (o servidor diz se já está protegido fora daqui). */
function SeloBackup({ documentoId }: { documentoId: string }) {
  const { data } = useQuery({ queryKey: chavesFila.documento(documentoId), queryFn: () => lerDocumento(documentoId), retry: false });
  if (!data) return null;
  const Icone = data.selo_backup.protegido ? ShieldCheck : ShieldAlert;
  return (
    <p className={cn("flex items-center gap-1.5 text-sm", data.selo_backup.protegido ? "text-sucesso" : "text-texto-suave")}>
      <Icone aria-hidden className="size-4" />
      {data.selo_backup.texto}
    </p>
  );
}

function Duplicatas({ duplicatas }: { duplicatas: RefDuplicata[] }) {
  if (duplicatas.length === 0) return null;
  return (
    <Aviso tom="aviso" titulo="Este arquivo já estava guardado">
      <ul className="flex flex-col gap-0.5 text-sm">
        {duplicatas.map((d) => (
          <li key={d.documento_id}>
            {d.titulo} · {d.categoria_nome}
            {d.pessoa_nome ? ` · ${d.pessoa_nome}` : ""}
          </li>
        ))}
      </ul>
    </Aviso>
  );
}

export function TelaCapturar() {
  const { compartilhado, modo } = useSearch({ from: "/app/capturar" });
  const navigate = useNavigate({ from: "/capturar" });
  const queryClient = useQueryClient();
  const { data: eu } = useQuery(consultaEu);
  const classifica = eu?.capacidades.editar_dados === true;
  const hoje = hojeNaCasa();

  const [paginas, setPaginas] = useState<Pagina[]>([]);
  const [lendo, setLendo] = useState(idValido(compartilhado));
  const [nadaChegou, setNadaChegou] = useState(compartilhado === "vazio" || compartilhado === "falhou");
  const [pessoa, setPessoa] = useState("");
  const [periodo, setPeriodo] = useState<Periodo>("hoje");
  const [de, setDe] = useState<DataIso | null>(hoje);
  const [ate, setAte] = useState<DataIso | null>(somarDias(hoje, 1));
  const [envio, setEnvio] = useState<Envio>({ fase: "editando" });
  const [faltando, setFaltando] = useState(false);
  // A mesma chave em todas as tentativas do mesmo envio: "Tentar de novo" nunca grava duas vezes.
  const chave = useRef(crypto.randomUUID());
  const ultimoPedido = useRef<"atestado" | "a_classificar">("atestado");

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

  const { pessoas } = usePessoasEscolhiveis(hoje);
  const intervalo = intervaloDoPeriodo(periodo, hoje, de, ate);
  const enviando = envio.fase === "enviando";
  const travada = enviando || envio.fase === "guardado";

  const acrescentar = (origem: Pagina["origem"]) => (arquivo: File) => setPaginas((ps) => [...ps, novaPagina(arquivo, origem)]);
  const remover = (id: string) => setPaginas((ps) => ps.filter((p) => p.id !== id));

  function recomecar() {
    setPaginas([]);
    setNadaChegou(false);
    setPessoa("");
    setPeriodo("hoje");
    setEnvio({ fase: "editando" });
    setFaltando(false);
    chave.current = crypto.randomUUID();
    if (compartilhado) void navigate({ search: (s) => ({ ...s, compartilhado: undefined }), replace: true });
  }

  async function descartar() {
    await apagarCompartilhado(compartilhado).catch(() => undefined);
    recomecar();
  }

  const origem = (): OrigemDocumento =>
    paginas.some((p) => p.origem === "compartilhado") ? "compartilhamento" : paginas.some((p) => p.origem === "camera") ? "celular" : "upload";

  /** Sobe os bytes que ainda não subiram, com o progresso somado pelo tamanho. */
  async function subirPaginas(): Promise<Pagina[]> {
    const total = paginas.reduce((t, p) => t + p.arquivo.size, 0) || 1;
    let feito = paginas.filter((p) => p.sha256).reduce((t, p) => t + p.arquivo.size, 0);
    const prontas: Pagina[] = [];
    for (const p of paginas) {
      if (p.sha256) {
        prontas.push(p);
        continue;
      }
      const r = await enviarComProgresso(p.arquivo, (f) => setEnvio({ fase: "enviando", fracao: Math.min(0.99, (feito + f * p.arquivo.size) / total) }));
      feito += p.arquivo.size;
      const pronta = { ...p, sha256: r.sha256 };
      prontas.push(pronta);
      setPaginas((ps) => ps.map((x) => (x.id === p.id ? pronta : x)));
    }
    return prontas;
  }

  async function enviar(tipo: "atestado" | "a_classificar") {
    if (tipo === "atestado" && (!pessoa || !intervalo)) {
      setFaltando(true);
      return;
    }
    ultimoPedido.current = tipo;
    setEnvio({ fase: "enviando", fracao: 0 });
    try {
      const prontas = await subirPaginas();
      const [primeira, ...resto] = prontas;
      if (!primeira?.sha256) return;
      const arquivo = (p: Pagina) => ({ sha256: p.sha256!, nome_original: p.arquivo.name });
      if (tipo === "atestado") {
        const resultado = await criarAtestado(
          { pessoa_id: pessoa, inicio: intervalo!.inicio, fim: intervalo!.fim, arquivos: prontas.map(arquivo), origem: origem() },
          chave.current,
        );
        setEnvio({ fase: "guardado", tipo, pessoa: pessoas.find((p) => p.id === pessoa)?.nome ?? "", intervalo: intervalo!, resultado });
      } else {
        const data = await dataSugerida(primeira.arquivo);
        const r = await criarAClassificar(
          {
            arquivo_sha256: primeira.sha256,
            nome_original: primeira.arquivo.name,
            mais_paginas: resto.map(arquivo),
            origem: origem(),
            ...(data ? { data_sugerida: data.data, data_sugerida_origem: data.origem } : {}),
          },
          chave.current,
        );
        setEnvio({ fase: "guardado", tipo, documentoId: r.id, duplicatas: r.duplicata_de });
      }
      void queryClient.invalidateQueries({ queryKey: ["documentos"] });
      void queryClient.invalidateQueries({ queryKey: ["pessoas", "documentos"] });
      await apagarCompartilhado(compartilhado).catch(() => undefined);
    } catch (e) {
      setEnvio(e instanceof ErroDeRede ? { fase: "sem_conexao" } : { fase: "erro", mensagem: mensagemDeErro(e) ?? "Algo deu errado." });
    }
  }

  const soDaCamera = paginas.some((p) => p.origem === "camera" && !p.sha256);
  const titulo = modo === "atestado" ? "Atestado" : "Enviar documento";

  if (envio.fase === "guardado")
    return (
      <div className="mx-auto flex max-w-2xl flex-col gap-5">
        <h1 className="text-3xl font-bold tracking-tight">{titulo}</h1>
        <section aria-label="Guardado" className="anima-item flex flex-col gap-3 rounded-3xl bg-superficie p-5 shadow-suave">
          <p className="flex items-center gap-2 text-xl font-semibold">
            <CircleCheck aria-hidden className="size-6 text-sucesso" />
            Guardado ✓
          </p>
          {envio.tipo === "atestado" ? (
            <>
              <p>
                Atestado de <strong>{envio.pessoa}</strong>, {textoIntervalo(envio.intervalo)}.
              </p>
              <p className="text-texto-suave">{textoAfeta(envio.resultado.afeta)}</p>
              <Duplicatas duplicatas={envio.resultado.duplicata_de} />
              <SeloBackup documentoId={envio.resultado.documento_id} />
            </>
          ) : (
            <>
              <p>{classifica ? "Está em “A classificar”." : "A Direção ou o Administrativo vão classificar."}</p>
              <Duplicatas duplicatas={envio.duplicatas} />
              {classifica ? (
                <SeloBackup documentoId={envio.documentoId} />
              ) : (
                <p className="flex items-center gap-1.5 text-sm text-texto-suave">
                  <ShieldAlert aria-hidden className="size-4" />
                  Salvo no servidor.
                </p>
              )}
            </>
          )}
        </section>
        <div className="flex flex-wrap gap-2">
          <Botao onClick={recomecar}>
            <Camera aria-hidden className="size-4" />
            Enviar outro
          </Botao>
          {classifica && envio.tipo === "a_classificar" && (
            <Link to="/documentos/a-classificar" className="inline-flex h-10 items-center rounded-xl px-4 font-semibold text-texto-suave hover:bg-texto/8">
              Ir para “A classificar”
            </Link>
          )}
        </div>
      </div>
    );

  return (
    <div className="mx-auto flex max-w-2xl flex-col gap-5 pb-4">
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
          <ListaPaginas paginas={paginas} aoRemover={remover} travada={travada} />
          {!travada && (
            <div className="flex flex-wrap items-start gap-2">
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
          )}
          {soDaCamera && <p className="text-sm text-texto-fraco">Esta foto ainda não está salva em lugar nenhum.</p>}

          {classifica && (
            <fieldset disabled={enviando} className="flex flex-col gap-5">
              <div className="flex flex-col gap-2">
                <p id="rotulo-pessoa" className="font-semibold">
                  De quem é?
                </p>
                <EscolhaPessoa pessoas={pessoas} valor={pessoa} aoMudar={setPessoa} max={4} />
                {faltando && !pessoa && <p className="text-sm text-perigo">Escolha a pessoa.</p>}
              </div>
              <div className="flex flex-col gap-2">
                <p className="font-semibold">Período do atestado</p>
                <Segmentos rotulo="Período do atestado" opcoes={PERIODOS} valor={periodo} aoMudar={setPeriodo} />
                {periodo === "intervalo" && (
                  <div className="grid grid-cols-2 gap-3">
                    <CampoData rotulo="De" valor={de} aoMudar={setDe} />
                    <CampoData rotulo="Até" valor={ate} aoMudar={setAte} />
                  </div>
                )}
                <p className="text-sm text-texto-suave" aria-live="polite">
                  {intervalo ? textoIntervalo(intervalo) : "A data final vem antes da inicial."}
                </p>
              </div>
            </fieldset>
          )}

          {envio.fase === "enviando" && (
            <div className="flex flex-col gap-2" aria-live="polite">
              <p className="font-semibold">Enviando {Math.round(envio.fracao * 100)}%…</p>
              <div
                role="progressbar"
                aria-label="Envio"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={Math.round(envio.fracao * 100)}
                className="h-2 overflow-hidden rounded-full bg-texto/8"
              >
                <div className="h-full origin-left rounded-full bg-primaria transition-transform duration-300" style={{ transform: `scaleX(${envio.fracao})` }} />
              </div>
            </div>
          )}
          {envio.fase === "sem_conexao" && (
            <Aviso tom="perigo" titulo="Não enviado: sem conexão.">
              <span className="flex items-center gap-1.5">
                <CloudOff aria-hidden className="size-4 shrink-0" />
                {paginas.length === 1 ? "A foto continua aqui" : "As fotos continuam aqui"}; não feche esta tela.
              </span>
            </Aviso>
          )}
          {envio.fase === "erro" && <Aviso tom="perigo" titulo="Não enviado">{envio.mensagem}</Aviso>}

          <div className="flex flex-col gap-2 sm:flex-row">
            {envio.fase === "sem_conexao" || envio.fase === "erro" ? (
              <Botao onClick={() => void enviar(ultimoPedido.current)}>
                <RotateCw aria-hidden className="size-4" />
                Tentar de novo
              </Botao>
            ) : classifica ? (
              <>
                <Botao carregando={enviando && ultimoPedido.current === "atestado"} disabled={enviando} onClick={() => void enviar("atestado")}>
                  Salvar
                </Botao>
                <Botao variante="secundaria" disabled={enviando} onClick={() => void enviar("a_classificar")}>
                  Só guardar o documento
                </Botao>
              </>
            ) : (
              <Botao carregando={enviando} onClick={() => void enviar("a_classificar")}>
                Enviar
              </Botao>
            )}
            {(envio.fase === "sem_conexao" || envio.fase === "erro") && (
              <Botao variante="fantasma" onClick={() => setEnvio({ fase: "editando" })}>
                Voltar
              </Botao>
            )}
          </div>
        </>
      )}
    </div>
  );
}
