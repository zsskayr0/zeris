// Cruzamento (F4): atestados sem ocorrência e ocorrências de atestado sem documento, com a ação que resolve cada um.
// A lista é do servidor; a tela só liga os dois lados.
import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { CircleCheck } from "lucide-react";
import { useState } from "react";
import { consultaAcervo, consultaDocumento } from "@/api/documentos";
import { consultaTiposOcorrencia } from "@/api/ficha";
import { type AtestadoSolto, consultaCruzamento, type Lado, ligarAOcorrencia, type OcorrenciaSolta } from "@/api/importarDocumentos";
import { criarOcorrencia } from "@/api/ocorrencias";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Segmentos } from "@/componentes/ui/segmentos";
import { type DataIso, formatarData } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";

export function TelaCruzamento() {
  const [lado, setLado] = useState<Lado>("documentos");
  const q = useInfiniteQuery(consultaCruzamento(lado));
  const [criar, setCriar] = useState<AtestadoSolto | null>(null);
  const [anexar, setAnexar] = useState<OcorrenciaSolta | null>(null);
  const deAtestado = lado === "documentos";
  const d = q.data?.pages[0];
  const atestados = q.data?.pages.flatMap((p) => p.documentos) ?? [];
  const ocorrencias = q.data?.pages.flatMap((p) => p.ocorrencias) ?? [];
  const vazio = deAtestado ? atestados.length === 0 : ocorrencias.length === 0;
  return (
    <div className="flex flex-col gap-4">
      <h1 className="text-3xl font-bold tracking-tight">Cruzamento de atestados</h1>
      <Segmentos
        rotulo="Lado"
        opcoes={[
          { valor: "documentos", rotulo: `Atestados sem ocorrência${d ? ` (${d.total_documentos})` : ""}` },
          { valor: "ocorrencias", rotulo: `Ocorrências sem atestado${d ? ` (${d.total_ocorrencias})` : ""}` },
        ]}
        valor={lado}
        aoMudar={setLado}
      />
      {q.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(q.error)}</Aviso>
      ) : !d ? (
        <div className="esqueleto h-32 rounded-3xl" />
      ) : vazio ? (
        <div className="flex flex-col items-center gap-2 rounded-3xl bg-superficie px-5 py-10 text-center shadow-suave">
          <CircleCheck aria-hidden className="size-8 text-sucesso" />
          <p className="font-semibold">Tudo ligado.</p>
        </div>
      ) : (
        <ul aria-label={deAtestado ? "Atestados sem ocorrência" : "Ocorrências sem atestado"} className="flex flex-col divide-y divide-borda rounded-3xl bg-superficie px-5 py-2 shadow-suave">
          {deAtestado
            ? atestados.map((i) => (
                <Linha key={i.documento_id} nome={i.nome} acao="Criar ocorrência" aoAgir={() => setCriar(i)}>
                  <Link to="/pessoas/$id" params={{ id: i.pessoa_id }} search={{ aba: "documentos" }} className="text-primaria hover:underline">
                    {i.titulo}
                  </Link>
                </Linha>
              ))
            : ocorrencias.map((i) => (
                <Linha key={i.ocorrencia_id} nome={i.nome} acao="Anexar documento" aoAgir={() => setAnexar(i)}>
                  <Link to="/pessoas/$id" params={{ id: i.pessoa_id }} search={{ aba: "ocorrencias", competencia: i.inicio.slice(0, 7) }} className="text-primaria hover:underline">
                    {i.tipo_nome} {formatarData(i.inicio)}
                    {i.fim && i.fim !== i.inicio ? ` a ${formatarData(i.fim)}` : ""}
                  </Link>
                </Linha>
              ))}
        </ul>
      )}
      {q.hasNextPage && (
        <Botao variante="secundaria" className="self-center" carregando={q.isFetchingNextPage} onClick={() => void q.fetchNextPage()}>
          Mostrar mais
        </Botao>
      )}
      <Dialogo aberto={criar !== null} aoFechar={() => setCriar(null)} titulo="Criar ocorrência" descricao={criar ? `Atestado · ${criar.nome}` : undefined} className="md:w-md">
        {criar && <FormCriar i={criar} aoFechar={() => setCriar(null)} />}
      </Dialogo>
      <Dialogo aberto={anexar !== null} aoFechar={() => setAnexar(null)} titulo="Anexar documento" descricao={anexar?.nome} className="md:w-md">
        {anexar && <FormAnexar i={anexar} aoFechar={() => setAnexar(null)} />}
      </Dialogo>
    </div>
  );
}

function Linha({ nome, acao, aoAgir, children }: { nome: string; acao: string; aoAgir: () => void; children: React.ReactNode }) {
  return (
    <li className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1 py-2.5">
      <span className="min-w-0">
        <span className="font-medium">{nome}</span>
        <span className="text-texto-suave"> · {children}</span>
      </span>
      <Botao variante="secundaria" tamanho="pequeno" onClick={aoAgir}>
        {acao}
      </Botao>
    </li>
  );
}

function useResolvido(aoFechar: () => void) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  return (texto: string) => {
    void qc.invalidateQueries({ queryKey: ["documentos"] });
    void qc.invalidateQueries({ queryKey: ["ocorrencias"] });
    aoFechar();
    avisar(texto);
  };
}

function FormCriar({ i, aoFechar }: { i: AtestadoSolto; aoFechar: () => void }) {
  const { data: tipos = [] } = useQuery(consultaTiposOcorrencia);
  const tipo = tipos.find((t) => t.ativo && t.nome.toLowerCase() === "atestado");
  // Só a data do próprio documento vem preenchida: a de arquivo ou de envio não é a do atestado.
  const doDocumento = useQuery(consultaDocumento(i.documento_id)).data?.data_referencia ?? null;
  const [escolhido, setInicio] = useState<DataIso | null>(null);
  const inicio = escolhido ?? doDocumento;
  const [fim, setFim] = useState<DataIso | null>(null);
  const feito = useResolvido(aoFechar);
  const criar = useMutation({
    mutationFn: async () => {
      const o = await criarOcorrencia({ pessoa_id: i.pessoa_id, tipo_id: tipo!.id, inicio: inicio!, fim: fim ?? inicio! }, null, crypto.randomUUID());
      await ligarAOcorrencia(i.documento_id, o.id);
    },
    onSuccess: () => feito("Ocorrência criada."),
  });
  return (
    <div className="flex flex-col gap-4">
      <div className="grid gap-4 sm:grid-cols-2">
        <CampoData rotulo="De" valor={inicio} aoMudar={(d) => d && setInicio(d)} autoFoco />
        <CampoData rotulo="Até" valor={fim ?? inicio} aoMudar={setFim} />
      </div>
      {criar.error && <Aviso tom="perigo">{mensagemDeErro(criar.error)}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao disabled={!tipo || !inicio} carregando={criar.isPending} onClick={() => criar.mutate()}>
          Criar
        </Botao>
      </div>
    </div>
  );
}

function FormAnexar({ i, aoFechar }: { i: OcorrenciaSolta; aoFechar: () => void }) {
  const q = useQuery(consultaAcervo({ pessoa_id: i.pessoa_id }));
  const feito = useResolvido(aoFechar);
  const ligar = useMutation({ mutationFn: (id: string) => ligarAOcorrencia(id, i.ocorrencia_id), onSuccess: () => feito("Documento anexado.") });
  // Os de data próxima (indicados pelo servidor) vêm primeiro.
  const perto = i.documentos_proximos.map((d) => ({ id: d.documento_id, titulo: d.titulo, detalhe: `Perto da data · ${formatarData(d.data)}` }));
  const outros = (q.data?.itens ?? [])
    .filter((d) => !perto.some((p) => p.id === d.id))
    .map((d) => ({ id: d.id, titulo: d.titulo, detalhe: [d.categoria_nome, d.data_referencia && formatarData(d.data_referencia)].filter(Boolean).join(" · ") }));
  const docs = [...perto, ...outros];
  return (
    <div className="flex flex-col gap-3">
      {q.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(q.error)}</Aviso>
      ) : !q.data ? (
        <div className="esqueleto h-24 rounded-2xl" />
      ) : docs.length === 0 ? (
        <p className="text-texto-suave">Nenhum documento desta pessoa.</p>
      ) : (
        <ul aria-label="Documentos da pessoa" className="flex max-h-80 flex-col divide-y divide-borda overflow-y-auto">
          {docs.map((d) => (
            <li key={d.id} className="flex items-center justify-between gap-3 py-2">
              <span className="min-w-0">
                <span className="block truncate font-medium">{d.titulo}</span>
                <span className="text-sm text-texto-fraco">{d.detalhe}</span>
              </span>
              <Botao variante="secundaria" tamanho="pequeno" carregando={ligar.isPending && ligar.variables === d.id} onClick={() => ligar.mutate(d.id)} aria-label={`Anexar ${d.titulo}`}>
                Anexar
              </Botao>
            </li>
          ))}
        </ul>
      )}
      {ligar.error && <Aviso tom="perigo">{mensagemDeErro(ligar.error)}</Aviso>}
      <Link to="/capturar" className="text-sm font-semibold text-primaria hover:underline">
        Enviar um arquivo novo
      </Link>
    </div>
  );
}
