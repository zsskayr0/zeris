// Importações de documentos (F4): os lotes do comando `zeris documentos importar`, com o relatório e quanto falta
// classificar em cada um. Só leitura.
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ChevronDown, FolderInput } from "lucide-react";
import { useState } from "react";
import { consultaImportacoes, type Importacao } from "@/api/importarDocumentos";
import { Aviso } from "@/componentes/ui/aviso";
import { formatarDataCurta } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";

export function TelaImportacoesDocumentos() {
  const q = useQuery(consultaImportacoes);
  return (
    <div className="flex flex-col gap-4">
      <h1 className="text-3xl font-bold tracking-tight">Importações</h1>
      {q.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(q.error)}</Aviso>
      ) : !q.data ? (
        <div className="esqueleto h-32 rounded-3xl" />
      ) : q.data.length === 0 ? (
        <div className="flex flex-col items-center gap-2 rounded-3xl bg-superficie px-5 py-10 text-center shadow-suave">
          <FolderInput aria-hidden className="size-8 text-texto-fraco" />
          <p className="font-semibold">Nenhuma pasta importada.</p>
        </div>
      ) : (
        <ul aria-label="Importações" className="flex flex-col gap-3">
          {q.data.map((i) => (
            <Lote key={i.id} i={i} />
          ))}
        </ul>
      )}
    </div>
  );
}

function Lote({ i }: { i: Importacao }) {
  const [aberto, setAberto] = useState(false);
  const pasta = i.pasta ?? "Importação";
  const total = i.novos;
  const feitos = i.classificados + i.descartados;
  return (
    <li className="rounded-3xl bg-superficie px-5 py-4 shadow-suave">
      <button type="button" aria-expanded={aberto} onClick={() => setAberto((v) => !v)} className="flex w-full items-center justify-between gap-3 text-left">
        <span className="min-w-0">
          <span className="block truncate font-semibold">{pasta}</span>
          <span className="block text-sm text-texto-suave">
            {formatarDataCurta(i.criado_em.slice(0, 10))}
            {i.criado_por ? ` · ${i.criado_por}` : ""} · {i.novos} novos · {i.ja_existiam} já existiam
            {i.ignorados.length > 0 ? ` · ${i.ignorados.length} ignorados` : ""}
          </span>
        </span>
        <ChevronDown aria-hidden className={cn("size-5 shrink-0 text-texto-fraco transition-transform", aberto && "rotate-180")} />
      </button>
      <div className="mt-3 flex items-center gap-3">
        <div role="progressbar" aria-label={`Classificação de ${pasta}`} aria-valuemin={0} aria-valuemax={total} aria-valuenow={feitos} className="h-2 flex-1 overflow-hidden rounded-full bg-texto/10">
          <div className="h-full rounded-full bg-primaria" style={{ width: `${total ? (100 * feitos) / total : 100}%` }} />
        </div>
        <span className="text-sm tabular-nums text-texto-suave">
          {feitos} de {total}
        </span>
        {i.a_classificar > 0 && (
          <Link to="/documentos/a-classificar" className="text-sm font-semibold text-primaria hover:underline">
            Classificar
          </Link>
        )}
      </div>
      {aberto && (
        <div className="mt-4 grid gap-4 md:grid-cols-2">
          <section>
            <h2 className="mb-1 text-xs font-semibold tracking-wide text-texto-fraco uppercase">Sugestões por pessoa</h2>
            <ul className="text-sm">
              {i.por_pessoa.map((p) => (
                <li key={p.pessoa ?? ""} className="flex justify-between gap-3 py-0.5">
                  <span className="truncate">{p.pessoa ?? "Sem pessoa"}</span>
                  <span className="tabular-nums">{p.quantidade}</span>
                </li>
              ))}
            </ul>
          </section>
          {i.ignorados.length > 0 && (
            <section>
              <h2 className="mb-1 text-xs font-semibold tracking-wide text-texto-fraco uppercase">Ignorados</h2>
              <ul className="text-sm">
                {i.ignorados.map((x) => (
                  <li key={x.caminho} className="py-0.5">
                    <span className="block truncate">{x.caminho}</span>
                    <span className="text-texto-fraco">{x.motivo}</span>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </div>
      )}
    </li>
  );
}
