import { zodResolver } from "@hookform/resolvers/zod";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { getRouteApi, Link, useNavigate } from "@tanstack/react-router";
import type { ReactNode } from "react";
import { useForm } from "react-hook-form";
import { z } from "zod";
import { api, chamar, ErroApi, ErroDeRede, eErroApi, type InfoLink } from "@/api/cliente";
import { chaves, consultaConvite, consultaEu, consultaInstalacao } from "@/api/consultas";
import { PalcoEntrada } from "@/componentes/PalcoEntrada";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { nomeDoDispositivo } from "@/lib/dispositivo";
import { mensagemDeErro } from "@/lib/erros";
import { formatarDataHora } from "@/lib/formato";
import { ROTULO_PAPEL } from "@/lib/papeis";
import {
  campoSenhaNova,
  campoUsuario,
  erroConfirmacao,
  senhasConferem,
} from "@/lib/regras";
import { Carregando } from "@/telas/Estados";

const rota = getRouteApi("/convite/$token");

const PECA_NOVO = "Peça um novo link à Direção.";
const OU_PECA_NOVO = "peça um novo link à Direção.";

/** Link que não serve mais: diz o porquê e o que fazer, sem formulário. */
export function explicarLinkIndisponivel(e: unknown): { titulo: string; texto: string } {
  if (e instanceof ErroDeRede) return { titulo: "Não foi possível falar com o servidor.", texto: "Confira a internet e o Tailscale e abra o link de novo." };
  if (e instanceof ErroApi) {
    if (e.status === 404) return { titulo: "Este link não existe.", texto: `Confira se o endereço chegou inteiro. Se chegou, ${OU_PECA_NOVO}` };
    if (e.codigo === "link_expirado") return { titulo: "Este link venceu.", texto: PECA_NOVO };
    if (e.codigo === "link_usado")
      return { titulo: "Este link já foi usado.", texto: `Se foi você, entre com o seu usuário e senha. Se não foi, ${OU_PECA_NOVO}` };
    if (e.codigo === "link_revogado") return { titulo: "Este link foi cancelado pela Direção.", texto: PECA_NOVO };
    if (e.status === 429) return { titulo: "Muitas tentativas com este link.", texto: "Espere 15 minutos e tente de novo." };
  }
  return { titulo: "Não foi possível abrir este link.", texto: PECA_NOVO };
}

/** Erros que dizem que o link não serve mais (na consulta ou ao enviar o formulário). */
function linkIndisponivel(e: unknown): boolean {
  return eErroApi(e, 404) || eErroApi(e, 410) || eErroApi(e, 429);
}

function Moldura({ children }: { children: ReactNode }) {
  const { data: instalacao } = useQuery(consultaInstalacao);
  return (
    <PalcoEntrada instituicao={instalacao?.nome_instituicao}>
      <div className="flex flex-col gap-6">{children}</div>
    </PalcoEntrada>
  );
}

const esquemaCadastro = z
  .object({ login: campoUsuario, senha: campoSenhaNova, confirmacao: z.string() })
  .refine(senhasConferem, erroConfirmacao);
const esquemaRedefinicao = z
  .object({ senha: campoSenhaNova, confirmacao: z.string() })
  .refine(senhasConferem, erroConfirmacao);
type Dados = { login?: string; senha: string; confirmacao: string };

/** Registro por convite ou redefinição de senha, pelo link que a Direção mandou (D22). */
export function TelaConvite() {
  const { token } = rota.useParams();
  const consulta = useQuery({
    ...consultaConvite(token),
    retry: (n, e) => e instanceof ErroDeRede && n < 2,
  });
  const { data: eu } = useQuery({ ...consultaEu, retry: false });

  if (consulta.isPending) return <Carregando />;
  if (consulta.isError) {
    const { titulo, texto } = explicarLinkIndisponivel(consulta.error);
    return (
      <Moldura>
        <Aviso tom="aviso" titulo={titulo}>
          <p>{texto}</p>
        </Aviso>
        <Link to="/entrar" className="self-center font-medium text-primaria underline underline-offset-2">
          Ir para a entrada
        </Link>
      </Moldura>
    );
  }
  return <Formulario token={token} info={consulta.data} conectadoComo={eu?.nome ?? null} />;
}

function Formulario({ token, info, conectadoComo }: { token: string; info: InfoLink; conectadoComo: string | null }) {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const cadastro = info.tipo === "cadastro";
  const form = useForm<Dados>({
    resolver: zodResolver(cadastro ? esquemaCadastro : esquemaRedefinicao),
    defaultValues: { login: "", senha: "", confirmacao: "" },
  });

  const aceitar = useMutation({
    mutationFn: (d: Dados) =>
      chamar(
        api.POST("/api/v1/convites/aceitar", {
          body: { token, senha: d.senha, login: cadastro ? d.login : null, dispositivo: nomeDoDispositivo() },
        }),
      ),
    onSuccess: async (eu) => {
      queryClient.clear();
      queryClient.setQueryData(chaves.eu, eu);
      await navigate({ to: "/" });
    },
    onError: (e) => {
      if (eErroApi(e, 409, "login_em_uso")) form.setError("login", { message: "Esse usuário já existe. Escolha outro." });
    },
  });

  // O link deixou de valer entre abrir a tela e enviar: mostra o porquê no lugar do formulário.
  if (aceitar.isError && linkIndisponivel(aceitar.error)) {
    const { titulo, texto } = explicarLinkIndisponivel(aceitar.error);
    return (
      <Moldura>
        <Aviso tom="aviso" titulo={titulo}>
          <p>{texto}</p>
        </Aviso>
        <Link to="/entrar" className="self-center font-medium text-primaria underline underline-offset-2">
          Ir para a entrada
        </Link>
      </Moldura>
    );
  }

  const erros = form.formState.errors;
  const erroGeral = aceitar.isError && !eErroApi(aceitar.error, 409, "login_em_uso") ? mensagemDeErro(aceitar.error) : null;

  return (
    <Moldura>
      <div className="flex flex-col gap-2">
        {info.tipo === "cadastro" ? (
          <>
            <h1 className="text-2xl font-semibold">Olá, {info.nome}</h1>
            <p>
              {info.convidado_por ? `${info.convidado_por} convidou você` : "Você foi convidado(a)"} para entrar no
              ZERIS como <strong>{ROTULO_PAPEL[info.papel]}</strong>. Escolha o seu usuário e a sua senha.
            </p>
          </>
        ) : (
          <>
            <h1 className="text-2xl font-semibold">Senha nova</h1>
            <p>
              Defina uma senha nova para <strong>{info.login}</strong> ({info.nome}).
            </p>
          </>
        )}
        <p className="text-sm text-texto-suave">Este link vale até {formatarDataHora(info.expira_em)}.</p>
      </div>
      {conectadoComo && (
        <Aviso tom="info">
          <p>Este aparelho está como {conectadoComo}. Ao continuar, passa para a conta deste link.</p>
        </Aviso>
      )}
      <form className="flex flex-col gap-4" noValidate onSubmit={form.handleSubmit((d) => aceitar.mutate(d))}>
        {info.tipo === "cadastro" ? (
          <Campo
            rotulo="Usuário"
            autoComplete="username"
            autoCapitalize="none"
            spellCheck={false}
            autoFocus
            erro={erros.login?.message}
            {...form.register("login")}
          />
        ) : (
          // Ajuda o gerenciador de senhas a associar a senha nova ao usuário certo.
          <input type="text" name="username" autoComplete="username" value={info.login} readOnly hidden />
        )}
        <Campo
          rotulo="Senha"
          type="password"
          autoComplete="new-password"
          autoFocus={!cadastro}
          erro={erros.senha?.message}
          {...form.register("senha")}
        />
        <Campo
          rotulo="Repita a senha"
          type="password"
          autoComplete="new-password"
          erro={erros.confirmacao?.message}
          {...form.register("confirmacao")}
        />
        {!cadastro && <p className="text-sm text-texto-suave">Os aparelhos conectados saem da conta.</p>}
        <div aria-live="assertive">{erroGeral && <Aviso tom="perigo">{erroGeral}</Aviso>}</div>
        <Botao type="submit" carregando={aceitar.isPending}>
          {cadastro ? "Criar minha conta" : "Salvar senha nova"}
        </Botao>
      </form>
    </Moldura>
  );
}
