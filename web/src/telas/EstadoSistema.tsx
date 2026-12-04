import { useQuery } from "@tanstack/react-query";
import { CircleCheck, CircleX, RefreshCw } from "lucide-react";
import type { ReactNode } from "react";
import { eErroApi, type EstadoSistema } from "@/api/cliente";
import { consultaEstado } from "@/api/consultas";
import { descreverProtecao } from "@/componentes/SeloProtecao";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { Cartao } from "@/componentes/ui/cartao";
import { formatarBytes, formatarDataHora, formatarInteiro } from "@/lib/formato";
import { cn } from "@/lib/utils";
import { Carregando } from "@/telas/Estados";

function Indicador({ ok, sim, nao }: { ok: boolean; sim: string; nao: string }) {
  const Icone = ok ? CircleCheck : CircleX;
  return (
    <span className={cn("inline-flex items-center gap-1.5", ok ? "text-sucesso" : "text-perigo")}>
      <Icone aria-hidden className="size-4" />
      {ok ? sim : nao}
    </span>
  );
}

function Linhas({ itens }: { itens: Array<[string, ReactNode]> }) {
  return (
    <dl className="flex flex-col gap-2">
      {itens.map(([rotulo, valor]) => (
        <div key={rotulo} className="flex flex-col sm:flex-row sm:gap-6">
          <dt className="text-texto-suave sm:w-44 sm:shrink-0">{rotulo}</dt>
          <dd className="tabular-nums">{valor}</dd>
        </div>
      ))}
    </dl>
  );
}

const nunca = <span className="text-texto-suave">nunca</span>;

function Conteudo({ e }: { e: EstadoSistema }) {
  const selo = descreverProtecao(e.protecao);
  const corSelo = { sucesso: "text-sucesso", perigo: "text-perigo", aviso: "text-aviso" }[selo.tom];
  return (
    <div className="grid gap-4 lg:grid-cols-2">
      <Cartao titulo="Proteção dos dados" className="lg:col-span-2">
        <div className="flex flex-col gap-3">
          <p className={cn("flex items-center gap-2 font-medium", corSelo)}>
            <selo.Icone aria-hidden className="size-5" />
            {selo.texto}
          </p>
          {e.backups.length === 0 ? (
            <Aviso tom="aviso" titulo="Nenhum destino de backup configurado.">
              <p>
                O backup contínuo para o PC e para o armazenamento externo entra junto com a VPS. Até o primeiro
                ensaio de restauração passar, o sistema não recebe dados reais.
              </p>
            </Aviso>
          ) : (
            <div className="overflow-x-auto">
              <table className="w-full text-left text-sm">
                <thead className="text-texto-suave">
                  <tr>
                    <th scope="col" className="py-2 pr-4 font-medium">Destino</th>
                    <th scope="col" className="py-2 pr-4 font-medium">Último sucesso</th>
                    <th scope="col" className="py-2 pr-4 font-medium">Última falha</th>
                    <th scope="col" className="py-2 font-medium">Mensagem</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-borda tabular-nums">
                  {e.backups.map((d) => (
                    <tr key={d.destino}>
                      <td className="py-2 pr-4 font-medium">{d.destino}</td>
                      <td className="py-2 pr-4">{d.ultimo_sucesso_em ? formatarDataHora(d.ultimo_sucesso_em) : nunca}</td>
                      <td className="py-2 pr-4">{d.ultima_falha_em ? formatarDataHora(d.ultima_falha_em) : "—"}</td>
                      <td className="py-2">{d.ultima_mensagem ?? "—"}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      </Cartao>

      <Cartao titulo="Banco de dados">
        <Linhas
          itens={[
            ["Integridade", <Indicador ok={e.banco_integro} sim="Íntegro" nao="Com problema" />],
            [
              "Versão da estrutura",
              e.versao_banco === e.versao_banco_suportada ? (
                String(e.versao_banco)
              ) : (
                <span className="text-perigo">
                  {e.versao_banco} (o programa espera {e.versao_banco_suportada})
                </span>
              ),
            ],
            [
              "Último snapshot",
              e.ultimo_snapshot
                ? `${formatarDataHora(e.ultimo_snapshot.criado_em)} · ${formatarBytes(e.ultimo_snapshot.tamanho_bytes)}`
                : nunca,
            ],
          ]}
        />
      </Cartao>

      <Cartao titulo="Documentos e disco">
        <Linhas
          itens={[
            ["Documentos guardados", formatarInteiro(e.documentos_registrados)],
            ["Espaço ocupado", formatarBytes(e.documentos_bytes)],
            ["Espaço livre no disco", e.disco_livre_bytes == null ? "—" : formatarBytes(e.disco_livre_bytes)],
          ]}
        />
      </Cartao>

      <Cartao titulo="Servidor">
        <Linhas
          itens={[
            ["Versão do ZERIS", e.versao_app],
            ["No ar desde", formatarDataHora(e.iniciado_em)],
            ["Usuários ativos", formatarInteiro(e.usuarios_ativos)],
            ["Sessões abertas", formatarInteiro(e.sessoes_ativas)],
          ]}
        />
      </Cartao>

      <Cartao titulo="Verificações">
        <Aviso tom="info" titulo="Ainda não agendadas.">
          <p>
            A verificação diária dos documentos e a restauração de teste entram com o backup. Por enquanto, a
            conferência é manual, com o comando <code className="font-mono">zeris verificar</code> no servidor.
          </p>
        </Aviso>
      </Cartao>
    </div>
  );
}

export function TelaEstadoSistema() {
  const consulta = useQuery(consultaEstado);
  return (
    <div className="flex max-w-5xl flex-col gap-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h1 className="font-display text-3xl font-bold tracking-tight">Estado do sistema</h1>
          <p className="text-texto-suave">Backup, banco de dados, documentos e servidor.</p>
        </div>
        <Botao variante="secundaria" carregando={consulta.isFetching} onClick={() => void consulta.refetch()}>
          {!consulta.isFetching && <RefreshCw aria-hidden className="size-4" />}
          Atualizar
        </Botao>
      </div>
      {consulta.isPending ? (
        <Carregando />
      ) : consulta.isError ? (
        <Aviso tom="perigo">
          {eErroApi(consulta.error, 403) ? "Só a Direção vê o estado do sistema." : consulta.error.message}
        </Aviso>
      ) : (
        <Conteudo e={consulta.data} />
      )}
    </div>
  );
}
