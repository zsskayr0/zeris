// Um documento: prévia, dados editáveis, nova versão e lixeira. Usado no painel lateral e na janela do explorador.
// Classe sensível mostra cadeado, a classe e "Acesso registrado" (o servidor grava cada abertura: ADR 0013).
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { FileUp, Lock, RotateCcw, ShieldAlert, ShieldCheck, Trash2 } from "lucide-react";
import { useMemo, useState } from "react";
import { alterarDocumento, type DocumentoVista, enviarComProgresso, paraLixeira, restaurar, ROTULO_ORIGEM, substituirArquivo } from "@/api/documentos";
import { type ClasseSensibilidade, consultaCategorias } from "@/api/ficha";
import { Previa } from "@/componentes/documentos/Previa";
import { AreaArquivo } from "@/componentes/ui/arquivo";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Seletor } from "@/componentes/ui/seletor";
import type { DataIso } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { TIPOS_CAPTURA } from "@/telas/Capturar";

export const ROTULO_CLASSE = {
  geral: "Geral",
  pessoal: "Pessoal",
  saude: "Saúde",
  beneficios: "Benefícios",
  remuneracao: "Remuneração",
  bancario: "Bancário",
  disciplinar: "Disciplinar",
  sensivel: "Sensível",
} as const satisfies Record<ClasseSensibilidade, string>;

export const versaoAtual = (d: DocumentoVista) => {
  const originais = d.versoes.filter((v) => !v.derivado);
  return originais.reduce((a, b) => (b.n > a.n ? b : a), originais[0] ?? d.versoes[0]!);
};

export function SeloBackup({ d }: { d: DocumentoVista }) {
  const Icone = d.selo_backup.protegido ? ShieldCheck : ShieldAlert;
  return (
    <span className={cn("flex items-center gap-1.5 text-sm", d.selo_backup.protegido ? "text-sucesso" : "text-texto-suave")}>
      <Icone aria-hidden className="size-4" />
      {d.selo_backup.texto}
    </span>
  );
}

/** `amplo`: na janela, a prévia fica ao lado dos campos. */
export function Detalhe({ d, amplo = false }: { d: DocumentoVista; amplo?: boolean }) {
  const qc = useQueryClient();
  const { data: categorias = [] } = useQuery(consultaCategorias);
  const [titulo, setTitulo] = useState(d.titulo);
  const [categoria, setCategoria] = useState(d.categoria_id);
  const [data, setData] = useState<DataIso | null>(d.data_referencia ?? null);
  const [validade, setValidade] = useState<DataIso | null>(d.valido_ate ?? null);
  const [progresso, setProgresso] = useState<number | null>(null);
  const v = versaoAtual(d);
  const mudou = titulo.trim() !== d.titulo || categoria !== d.categoria_id || data !== (d.data_referencia ?? null) || validade !== (d.valido_ate ?? null);
  const atualizar = () => void qc.invalidateQueries({ queryKey: ["documentos"] });
  const salvar = useMutation({
    mutationFn: () => alterarDocumento(d.id, { versao: d.versao, titulo: titulo.trim(), categoria_id: categoria, data_referencia: data, valido_ate: validade }),
    onSuccess: atualizar,
  });
  const lixeira = useMutation({ mutationFn: () => (d.estado === "lixeira" ? restaurar(d.id, d.versao) : paraLixeira(d.id, d.versao)), onSuccess: atualizar });
  const substituir = useMutation({
    mutationFn: async (f: File) => {
      const r = await enviarComProgresso(f, setProgresso);
      return substituirArquivo(d.id, d.versao, r.sha256, f.name);
    },
    onSettled: () => setProgresso(null),
    onSuccess: atualizar,
  });
  const sensivel = d.classe_sensibilidade !== "geral";
  const opcoesCat = useMemo(() => categorias.filter((c) => c.ativa || c.id === d.categoria_id).map((c) => ({ valor: c.id, rotulo: c.nome })), [categorias, d.categoria_id]);

  return (
    <div className={cn("flex flex-col gap-4", amplo && "lg:grid lg:grid-cols-2 lg:items-start lg:gap-6")}>
      <Previa key={`${d.id}-${v.n}`} documentoId={d.id} versao={v.n} mime={v.mime} nome={d.titulo} className={cn("h-120", amplo ? "lg:h-160" : "order-1")} />
      <div className={cn("flex flex-col gap-4", !amplo && "contents")}>
      <div className="flex flex-col gap-1">
        <h2 className="truncate text-xl font-semibold">{d.titulo}</h2>
        <p className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-texto-suave">
          {d.pessoa_id ? (
            <Link to="/pessoas/$id" params={{ id: d.pessoa_id }} search={{ aba: "documentos" }} className="font-medium text-primaria hover:underline">
              {d.pessoa_nome}
            </Link>
          ) : (
            <span>Sem pessoa</span>
          )}
          <span>{ROTULO_ORIGEM[d.origem]}</span>
          <span>versão {v.n}</span>
        </p>
        {sensivel && (
          <p className="flex items-center gap-1.5 text-sm text-aviso">
            <Lock aria-hidden className="size-4" />
            {ROTULO_CLASSE[d.classe_sensibilidade]} · Acesso registrado
          </p>
        )}
        <SeloBackup d={d} />
      </div>
      {d.estado === "ativo" && (
        <div className={cn("grid gap-3 sm:grid-cols-2", !amplo && "order-2 sm:grid-cols-1")}>
          <Campo rotulo="Título" value={titulo} onChange={(e) => setTitulo(e.target.value)} />
          <div className="flex flex-col gap-1.5">
            <span className="text-sm font-medium text-texto-suave">Categoria</span>
            <Seletor rotulo="Categoria" opcoes={opcoesCat} valor={categoria} aoMudar={setCategoria} />
          </div>
          <CampoData rotulo="Data do documento" valor={data} aoMudar={setData} />
          <CampoData rotulo="Válido até" valor={validade} aoMudar={setValidade} />
        </div>
      )}
      {(salvar.error || lixeira.error || substituir.error) && <Aviso tom="perigo">{mensagemDeErro(salvar.error ?? lixeira.error ?? substituir.error)}</Aviso>}
      {progresso != null && <p aria-live="polite">Enviando {Math.round(progresso * 100)}%…</p>}
      <div className={cn("flex flex-wrap items-start gap-2", !amplo && "order-3")}>
        {d.estado === "ativo" && (
          <>
            <Botao disabled={!mudou || !titulo.trim()} carregando={salvar.isPending} onClick={() => salvar.mutate()}>
              Salvar
            </Botao>
            <AreaArquivo
              accept={TIPOS_CAPTURA}
              compacto
              rotuloBotao="Substituir arquivo"
              icone={FileUp}
              recusa="Esse tipo de arquivo não é aceito."
              desativado={substituir.isPending}
              aoEscolher={(f) => substituir.mutate(f)}
            />
          </>
        )}
        <Botao variante={d.estado === "lixeira" ? "secundaria" : "fantasma"} carregando={lixeira.isPending} onClick={() => lixeira.mutate()}>
          {d.estado === "lixeira" ? <RotateCcw aria-hidden className="size-4" /> : <Trash2 aria-hidden className="size-4" />}
          {d.estado === "lixeira" ? "Restaurar" : "Para a lixeira"}
        </Botao>
      </div>
      </div>
    </div>
  );
}
