// Aba "Documentos" (F1, fatia 1b, spec §4 e §5.8): anexos com categoria, data de referência e validade; arrastar e soltar.
// Prévia (fatia 3): PDF, imagem e DOCX numa janela grande, isolada num iframe com sandbox.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { CalendarX2, Eye, FileText, FileUp, Image as IconeImagem } from "lucide-react";
import { useMemo, useState } from "react";
import {
  chavesFicha,
  consultaCategorias,
  consultaDocumentos,
  criarDocumento,
  type Documento,
  documentoParaLixeira,
  enviarArquivo,
  type PerfilCompleto,
} from "@/api/ficha";
import { chavesPessoas } from "@/api/pessoas";
import { Previa } from "@/componentes/documentos/Previa";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { AreaArquivo } from "@/componentes/ui/arquivo";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Seletor } from "@/componentes/ui/seletor";
import { formatarData, formatarDataCurta, hoje, somarDias } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { formatarBytes } from "@/lib/formato";
import { cn } from "@/lib/utils";
import { Excluir, Vazio } from "./comum";

/** Tipos aceitos (ADR 0003): o servidor confere de novo pelos bytes mágicos. */
const TIPOS = "application/pdf,image/jpeg,image/png,image/webp,application/vnd.openxmlformats-officedocument.wordprocessingml.document";

export function Documentos({ p, podeEditar }: { p: PerfilCompleto; podeEditar: boolean }) {
  const docs = useQuery(consultaDocumentos(p.id));
  const { data: categorias } = useQuery(consultaCategorias);
  const [filtro, setFiltro] = useState("");
  const [arquivo, setArquivo] = useState<File | null>(null);
  const hj = hoje();
  const lista = useMemo(() => (docs.data ?? []).filter((d) => !filtro || d.categoria_id === filtro), [docs.data, filtro]);
  const presentes = new Set((docs.data ?? []).map((d) => d.categoria_id));
  return (
    <div className="flex flex-col gap-4">
      {podeEditar && (
        <AreaArquivo
          accept={TIPOS}
          rotuloBotao="Escolher arquivo"
          recusa="Este tipo de arquivo não é aceito. Use PDF, JPEG, PNG, WebP ou DOCX."
          dica="PDF, JPEG, PNG, WebP ou DOCX."
          textoArraste="Arraste um documento para cá ou"
          textoSoltar="Solte para anexar."
          icone={FileUp}
          aoEscolher={setArquivo}
        />
      )}
      <section className="anima-item rounded-3xl bg-superficie px-5 py-4 shadow-suave">
        <div className="mb-1 flex flex-wrap items-center justify-between gap-3">
          <h2 className="text-xs font-semibold tracking-wide text-texto-fraco uppercase">Documentos</h2>
          <Seletor
            rotulo="Categoria"
            opcoes={[{ valor: "", rotulo: "Todas as categorias" }, ...(categorias ?? []).filter((c) => presentes.has(c.id)).map((c) => ({ valor: c.id, rotulo: c.nome }))]}
            valor={filtro}
            aoMudar={setFiltro}
            className="h-9 w-auto min-w-52"
          />
        </div>
        {docs.isPending ? (
          <div aria-busy className="flex flex-col gap-2 py-2">
            {[0, 1, 2].map((i) => (
              <span key={i} className="esqueleto h-14 rounded-2xl" />
            ))}
          </div>
        ) : docs.isError ? (
          <Aviso tom="perigo">{mensagemDeErro(docs.error)}</Aviso>
        ) : lista.length === 0 ? (
          <Vazio>{filtro ? "Nenhum documento nesta categoria." : "Nenhum documento anexado."}</Vazio>
        ) : (
          <ul aria-label="Documentos anexados" className="flex flex-col divide-y divide-borda">
            {lista.map((d) => (
              <ItemDocumento key={d.id} d={d} p={p} hj={hj} podeEditar={podeEditar} />
            ))}
          </ul>
        )}
      </section>
      {arquivo && <EnviarDocumento arquivo={arquivo} aoFechar={() => setArquivo(null)} pessoaId={p.id} />}
    </div>
  );
}

function Validade({ validade, hj }: { validade: string; hj: string }) {
  if (validade < hj)
    return (
      <span className="inline-flex items-center gap-1 rounded-full bg-perigo-fundo px-2 py-0.5 text-xs font-medium text-perigo">
        <CalendarX2 aria-hidden className="size-3" />
        Vencido em {formatarDataCurta(validade)}
      </span>
    );
  const breve = validade <= somarDias(hj, 30);
  return (
    <span className={cn("rounded-full px-2 py-0.5 text-xs font-medium", breve ? "bg-aviso-fundo text-aviso" : "bg-texto/6 text-texto-suave")}>
      {breve ? "Vence" : "Válido até"} {formatarDataCurta(validade)}
    </span>
  );
}

function ItemDocumento({ d, p, hj, podeEditar }: { d: Documento; p: PerfilCompleto; hj: string; podeEditar: boolean }) {
  const [vendo, setVendo] = useState(false);
  const atual = d.versoes.at(-1);
  const Icone = atual?.mime.startsWith("image/") ? IconeImagem : FileText;
  return (
    <li className="flex items-center gap-3 py-3">
      <span aria-hidden className="grid size-10 shrink-0 place-items-center rounded-xl bg-texto/6 text-texto-suave">
        <Icone className="size-5" strokeWidth={1.75} />
      </span>
      <span className="flex min-w-0 flex-1 flex-col gap-0.5">
        <span className="flex flex-wrap items-center gap-2">
          <span className="truncate font-medium">{d.titulo}</span>
          <span className="rounded-md bg-primaria-fundo px-1.5 py-0.5 text-xs font-semibold text-primaria">{d.categoria_nome}</span>
          {d.valido_ate && <Validade validade={d.valido_ate} hj={hj} />}
        </span>
        <span className="text-sm text-texto-suave tabular-nums">
          {d.data_referencia ? `Data do documento: ${formatarData(d.data_referencia)}` : "Sem data de referência"}
          <span className="text-texto-fraco">
            {" · "}enviado em {formatarDataCurta(d.criado_em.slice(0, 10))}
            {d.criado_por && ` por ${d.criado_por}`}
            {atual && ` · ${formatarBytes(atual.tamanho)}`}
            {d.versoes.length > 1 && ` · ${d.versoes.length} versões`}
          </span>
        </span>
        {d.observacao && <span className="text-sm text-texto-suave">{d.observacao}</span>}
      </span>
      <button
        type="button"
        onClick={() => setVendo(true)}
        aria-label={`Ver ${d.titulo}`}
        className="grid size-9 shrink-0 place-items-center rounded-lg text-texto-suave transition-colors hover:bg-texto/6 hover:text-texto"
      >
        <Eye aria-hidden className="size-4" />
      </button>
      <Dialogo aberto={vendo} aoFechar={() => setVendo(false)} titulo={d.titulo} descricao={d.categoria_nome} className="md:w-4xl md:max-w-4xl">
        {vendo && atual && (
          <div className="px-6 pb-6">
            <Previa documentoId={d.id} versao={atual.n} mime={atual.mime} nome={d.titulo} className="h-120 sm:h-160" />
          </div>
        )}
      </Dialogo>
      {podeEditar && (
        <Excluir
          rotulo={`Excluir ${d.titulo}`}
          titulo="Mover para a lixeira"
          descricao={
            <>
              <strong className="text-texto">{d.titulo}</strong> sai do perfil de {p.nome} e vai para a lixeira, de onde ainda pode voltar.
            </>
          }
          pessoaId={p.id}
          excluir={() => documentoParaLixeira(d.id, d.versao)}
          sucesso="Documento movido para a lixeira."
          chaves={[chavesFicha.documentos(p.id)]}
        />
      )}
    </li>
  );
}

function EnviarDocumento({ arquivo, aoFechar, pessoaId }: { arquivo: File; aoFechar: () => void; pessoaId: string }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const { data: categorias } = useQuery(consultaCategorias);
  const [titulo, setTitulo] = useState(arquivo.name.replace(/\.[^.]+$/, ""));
  const [categoria, setCategoria] = useState("");
  const [referencia, setReferencia] = useState<string | null>(null);
  const [validade, setValidade] = useState<string | null>(null);
  const [obs, setObs] = useState("");
  const [erros, setErros] = useState<{ titulo?: string; categoria?: string; validade?: string; geral?: string }>({});
  const [salvando, setSalvando] = useState(false);
  // Um diálogo, um documento: a chave vale para as novas tentativas deste envio.
  const [chave] = useState(() => crypto.randomUUID());
  const cat = categorias?.find((c) => c.id === categoria);

  async function enviar() {
    const e: typeof erros = {};
    if (!titulo.trim()) e.titulo = "Informe o título.";
    if (!categoria) e.categoria = "Escolha a categoria.";
    if (cat?.exige_validade && !validade) e.validade = `${cat.nome} pede a validade.`;
    setErros(e);
    if (Object.keys(e).length) return;
    setSalvando(true);
    try {
      // Os bytes primeiro (o servidor confere o tipo e devolve o SHA-256); depois, o registro com a categoria.
      const enviado = await enviarArquivo(arquivo);
      await criarDocumento(pessoaId, {
        arquivo_sha256: enviado.sha256,
        categoria_id: categoria,
        titulo: titulo.trim(),
        nome_original: arquivo.name,
        data_referencia: referencia,
        valido_ate: validade,
        observacao: obs.trim() || null,
      }, chave);
      void qc.invalidateQueries({ queryKey: chavesFicha.documentos(pessoaId) });
      void qc.invalidateQueries({ queryKey: chavesPessoas.perfil(pessoaId) });
      aoFechar();
      avisar("Documento anexado.");
    } catch (err) {
      setErros({ geral: mensagemDeErro(err) ?? undefined });
    } finally {
      setSalvando(false);
    }
  }

  return (
    <Dialogo aberto aoFechar={aoFechar} titulo="Anexar documento" className="md:w-lg">
      <form
        noValidate
        onSubmit={(ev) => {
          ev.preventDefault();
          void enviar();
        }}
        className="flex flex-col gap-4"
      >
        <p className="flex items-center gap-2 rounded-xl bg-texto/4 px-3 py-2 text-sm">
          <FileText aria-hidden className="size-4 shrink-0 text-texto-suave" />
          <span className="min-w-0 flex-1 truncate">{arquivo.name}</span>
          <span className="text-texto-fraco tabular-nums">{formatarBytes(arquivo.size)}</span>
        </p>
        <Campo rotulo="Título" autoComplete="off" data-autofocus value={titulo} erro={erros.titulo} onChange={(ev) => setTitulo(ev.target.value)} />
        <div className="flex flex-col gap-1.5">
          <span className="text-sm font-medium text-texto-suave">Categoria</span>
          <Seletor
            rotulo="Categoria"
            opcoes={(categorias ?? []).filter((c) => c.ativa).map((c) => ({ valor: c.id, rotulo: c.nome, ...(c.exige_validade ? { descricao: "Pede a validade" } : {}) }))}
            valor={categoria}
            aoMudar={setCategoria}
          />
          {erros.categoria && (
            <p role="alert" className="text-sm text-perigo">
              {erros.categoria}
            </p>
          )}
        </div>
        <div className="grid gap-4 sm:grid-cols-2">
          <CampoData rotulo="Data do documento (opcional)" valor={referencia} aoMudar={setReferencia} />
          <CampoData rotulo={cat?.exige_validade ? "Validade" : "Validade (opcional)"} valor={validade} aoMudar={setValidade} erro={erros.validade ?? null} />
        </div>
        <Campo rotulo="Observação (opcional)" autoComplete="off" value={obs} onChange={(ev) => setObs(ev.target.value)} />
        {erros.geral && <Aviso tom="perigo">{erros.geral}</Aviso>}
        <div className="flex justify-end gap-2">
          <Botao variante="fantasma" onClick={aoFechar}>
            Cancelar
          </Botao>
          <Botao type="submit" carregando={salvando}>
            Anexar
          </Botao>
        </div>
      </form>
    </Dialogo>
  );
}
