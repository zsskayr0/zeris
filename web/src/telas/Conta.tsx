import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { KeyRound, ShieldCheck } from "lucide-react";
import { api, type Aparelho, chamar } from "@/api/cliente";
import { chaves, consultaEu, consultaMinhasSessoes } from "@/api/consultas";
import { Avatar } from "@/componentes/Avatar";
import { Cabecalho, Linha, Secao } from "@/componentes/config/pecas";
import { ListaAparelhos } from "@/componentes/ListaAparelhos";
import { Aviso } from "@/componentes/ui/aviso";
import { mensagemDeErro } from "@/lib/erros";
import { ROTULO_PAPEL } from "@/lib/papeis";
import { usePreferencias } from "@/lib/usePreferencias";
import { aoSair } from "@/telas/Casca";
import { Carregando } from "@/telas/Estados";

/** Perfil: dados, senha e os aparelhos conectados (spec F0 §5.6). */
export function TelaConta() {
  const { data: eu } = useQuery(consultaEu);
  const { preferencias } = usePreferencias();
  const sessoes = useQuery(consultaMinhasSessoes);
  const queryClient = useQueryClient();
  const navigate = useNavigate();

  const encerrar = useMutation({
    mutationFn: (a: Aparelho) =>
      chamar(api.DELETE("/api/v1/eu/sessoes/{id}", { params: { path: { id: a.id } } })).then(() => a),
    onSuccess: async (a) => {
      if (a.atual) await aoSair(queryClient, navigate);
      else await queryClient.invalidateQueries({ queryKey: chaves.minhasSessoes });
    },
  });

  if (!eu) return null;
  return (
    <div className="flex flex-col gap-6">
      <Cabecalho titulo="Perfil" />

      <div data-config="nome" className="flex flex-col items-center gap-3 text-center">
        <Avatar nome={eu.nome} login={eu.login} matiz={preferencias.avatar_matiz} simbolo={preferencias.avatar_simbolo} className="size-18 text-2xl" />
        <div data-config="usuario" className="flex min-w-0 flex-col">
          <span className="font-display text-2xl break-words">{eu.nome}</span>
          <span className="text-texto-fraco">@{eu.login}</span>
        </div>
      </div>

      <Secao titulo="Conta">
        <Linha Icone={ShieldCheck} titulo="Papel" descricao="Nome e papel: só a Direção altera.">
          <span className="text-texto-suave">{ROTULO_PAPEL[eu.papel]}</span>
        </Linha>
        <Linha Icone={KeyRound} titulo="Senha" descricao="Ao trocar, os outros aparelhos saem da conta.">
          <Link
            to="/trocar-senha"
            className="inline-flex h-8 items-center rounded-lg bg-texto/8 px-3 text-xs font-semibold transition-colors hover:bg-texto/12"
          >
            Trocar senha
          </Link>
        </Linha>
      </Secao>

      <div className="flex flex-col gap-2">
        <Secao titulo="Aparelhos conectados">
          {sessoes.isPending ? (
            <div className="px-4 py-3">
              <Carregando />
            </div>
          ) : sessoes.isError ? (
            <div className="p-3">
              <Aviso tom="perigo">{mensagemDeErro(sessoes.error)}</Aviso>
            </div>
          ) : (
            <div className="px-4 py-1">
              <ListaAparelhos
                aparelhos={sessoes.data}
                encerrando={encerrar.isPending ? (encerrar.variables?.id ?? null) : null}
                aoEncerrar={(a) => encerrar.mutate(a)}
              />
            </div>
          )}
        </Secao>
        <div aria-live="assertive" className="empty:hidden">
          {encerrar.isError && <Aviso tom="perigo">{mensagemDeErro(encerrar.error)}</Aviso>}
        </div>
        <p className="px-1 text-xs text-texto-fraco">Não reconhece algum? Encerre e troque a senha.</p>
      </div>
    </div>
  );
}
