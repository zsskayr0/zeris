import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { KeyRound } from "lucide-react";
import { api, type Aparelho, chamar } from "@/api/cliente";
import { chaves, consultaEu, consultaMinhasSessoes } from "@/api/consultas";
import { ListaAparelhos } from "@/componentes/ListaAparelhos";
import { Aviso } from "@/componentes/ui/aviso";
import { Cartao } from "@/componentes/ui/cartao";
import { mensagemDeErro } from "@/lib/erros";
import { ROTULO_PAPEL } from "@/lib/papeis";
import { aoSair } from "@/telas/Casca";
import { Carregando } from "@/telas/Estados";

/** Minha conta: dados, senha e os aparelhos conectados (spec F0 §5.6). */
export function TelaConta() {
  const { data: eu } = useQuery(consultaEu);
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
    <div className="flex max-w-3xl flex-col gap-6">
      <h2 className="text-2xl font-bold tracking-tight">Minha conta</h2>

      <Cartao titulo="Seus dados">
        <dl className="flex flex-col gap-2">
          {(
            [
              ["Nome", eu.nome],
              ["Usuário", eu.login],
              ["Papel", ROTULO_PAPEL[eu.papel]],
            ] as const
          ).map(([rotulo, valor]) => (
            <div key={rotulo} className="flex flex-col sm:flex-row sm:gap-6">
              <dt className="text-texto-suave sm:w-44 sm:shrink-0">{rotulo}</dt>
              <dd>{valor}</dd>
            </div>
          ))}
        </dl>
        <p className="mt-3 text-sm text-texto-fraco">Nome e papel: só a Direção altera.</p>
      </Cartao>

      <Cartao titulo="Senha">
        <div className="flex flex-col gap-2">
          <p className="text-texto-suave">Os outros aparelhos saem da conta.</p>
          <Link
            to="/trocar-senha"
            className="inline-flex h-10 items-center gap-2 self-start rounded-xl bg-texto/8 px-4 font-semibold text-texto transition-all duration-200 ease-mola hover:bg-texto/12 active:scale-97"
          >
            <KeyRound aria-hidden className="size-4" />
            Trocar senha
          </Link>
        </div>
      </Cartao>

      <Cartao titulo="Meus aparelhos">
        <div className="flex flex-col gap-3">
          <p className="text-texto-suave">Não reconhece algum? Encerre e troque a senha.</p>
          {sessoes.isPending ? (
            <Carregando />
          ) : sessoes.isError ? (
            <Aviso tom="perigo">{mensagemDeErro(sessoes.error)}</Aviso>
          ) : (
            <ListaAparelhos
              aparelhos={sessoes.data}
              encerrando={encerrar.isPending ? (encerrar.variables?.id ?? null) : null}
              aoEncerrar={(a) => encerrar.mutate(a)}
            />
          )}
          <div aria-live="assertive" className="empty:hidden">
            {encerrar.isError && <Aviso tom="perigo">{mensagemDeErro(encerrar.error)}</Aviso>}
          </div>
        </div>
      </Cartao>
    </div>
  );
}
