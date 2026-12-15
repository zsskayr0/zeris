import { useQuery, useQueryClient } from "@tanstack/react-query";
import { CircleCheck, CircleX, RefreshCw } from "lucide-react";
import { type ReactNode, useState } from "react";
import { eErroApi, type EstadoSistema } from "@/api/cliente";
import { consultaEstado, consultaEu } from "@/api/consultas";
import { alterarLocal, consultaLocal } from "@/api/escala";
import { SeletorMunicipio, SeletorUf } from "@/componentes/config/Local";
import { Cabecalho, Secao } from "@/componentes/config/pecas";
import { descreverProtecao } from "@/componentes/SeloProtecao";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { mensagemDeErro } from "@/lib/erros";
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
    <dl className="divide-y divide-borda">
      {itens.map(([rotulo, valor]) => (
        <div key={rotulo} className="flex min-h-11 flex-wrap items-center justify-between gap-x-4 px-4 py-2">
          <dt className="font-medium">{rotulo}</dt>
          <dd className="text-texto-suave tabular-nums">{valor}</dd>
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
    <div className="flex flex-col gap-6">
      <Secao titulo="Proteção dos dados">
        <div className="flex flex-col gap-3 px-4 py-3">
          <p className={cn("flex items-center gap-2 font-medium", corSelo)}>
            <selo.Icone aria-hidden className="size-5" />
            {selo.texto}
          </p>
          {e.backups.length === 0 ? (
            <Aviso tom="aviso" titulo="Nenhum destino de backup configurado.">
              <p>Entra junto com a VPS. Até a primeira restauração de teste, nada de dados reais.</p>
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
                <tbody className="tabular-nums">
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
      </Secao>

      <Secao titulo="Banco de dados">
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
      </Secao>

      <Secao titulo="Documentos e disco">
        <Linhas
          itens={[
            ["Documentos guardados", formatarInteiro(e.documentos_registrados)],
            ["Espaço ocupado", formatarBytes(e.documentos_bytes)],
            ["Espaço livre no disco", e.disco_livre_bytes == null ? "—" : formatarBytes(e.disco_livre_bytes)],
          ]}
        />
      </Secao>

      <Secao titulo="Servidor">
        <Linhas
          itens={[
            ["Versão do ZERIS", e.versao_completa],
            ["Instalado em", e.instalado_em ? formatarDataHora(e.instalado_em) : "—"],
            [
              "Versão publicada em",
              e.publicado_em ? (
                <>
                  {formatarDataHora(e.publicado_em)}
                  {e.publicado_em_fonte === "primeiro_arranque" && <span className="ml-1.5 text-xs text-texto-fraco">(primeiro arranque)</span>}
                </>
              ) : (
                "—"
              ),
            ],
            ["No ar desde", formatarDataHora(e.iniciado_em)],
            ["Usuários ativos", formatarInteiro(e.usuarios_ativos)],
            ["Sessões abertas", formatarInteiro(e.sessoes_ativas)],
          ]}
        />
      </Secao>

      <LocalDaCasa />

      <Secao titulo="Verificações">
        <div className="p-3">
          <Aviso tom="info" titulo="Ainda não agendadas.">
            <p>
              Entram com o backup. Por enquanto, rode <code className="font-mono">zeris verificar</code> no servidor.
            </p>
          </Aviso>
        </div>
      </Secao>
    </div>
  );
}

/** UF e município da casa: alimentam os feriados estaduais e municipais. Todos leem; só a Direção grava. */
function LocalDaCasa() {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const { data: eu } = useQuery(consultaEu);
  const { data: local } = useQuery(consultaLocal);
  const [gravando, setGravando] = useState(false);
  const pode = eu?.capacidades.administrar_plataforma === true;

  async function gravar(uf: string | null, ibge: string | null) {
    setGravando(true);
    try {
      const novo = await alterarLocal({ uf: uf ?? "", municipio_ibge: ibge ?? "" });
      qc.setQueryData(consultaLocal.queryKey, novo);
      void qc.invalidateQueries({ queryKey: ["feriados"] });
      avisar("Local da instituição salvo.");
    } catch (x) {
      avisar(mensagemDeErro(x) ?? "Não foi possível salvar o local.", "perigo");
    } finally {
      setGravando(false);
    }
  }

  return (
    <Secao titulo="Local da instituição">
      {!local ? (
        <div className="px-4 py-3">
          <Carregando />
        </div>
      ) : pode ? (
        <div className={cn("grid gap-3 p-4 sm:grid-cols-3", gravando && "pointer-events-none opacity-60")}>
          <div className="flex flex-col gap-1.5">
            <span className="text-sm font-medium">UF</span>
            <SeletorUf valor={local.uf ?? null} aoMudar={(uf) => void gravar(uf, null)} />
          </div>
          <div className="flex flex-col gap-1.5 sm:col-span-2">
            <span className="text-sm font-medium">Município</span>
            <SeletorMunicipio
              uf={local.uf ?? null}
              valor={local.municipio_ibge ?? null}
              rotuloAtual={local.municipio_nome ?? undefined}
              aoMudar={(ibge) => void gravar(local.uf ?? null, ibge)}
            />
          </div>
        </div>
      ) : (
        <Linhas
          itens={[
            ["UF", local.uf ?? "—"],
            ["Município", local.municipio_nome ?? "—"],
          ]}
        />
      )}
    </Secao>
  );
}

export function TelaEstadoSistema() {
  const consulta = useQuery(consultaEstado);
  return (
    <div className="flex flex-col gap-6">
      <Cabecalho titulo="Estado do sistema">
        <Botao variante="secundaria" tamanho="pequeno" carregando={consulta.isFetching} onClick={() => void consulta.refetch()}>
          {!consulta.isFetching && <RefreshCw aria-hidden className="size-3.5" />}
          Atualizar
        </Botao>
      </Cabecalho>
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
