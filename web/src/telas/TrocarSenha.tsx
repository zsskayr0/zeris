import { zodResolver } from "@hookform/resolvers/zod";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useForm } from "react-hook-form";
import { z } from "zod";
import { api, chamar, ErroApi, ErroDeRede } from "@/api/cliente";
import { chaves, consultaEu } from "@/api/consultas";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { useSair } from "@/telas/Casca";

/** Espelha `SENHA_MIN_CARACTERES` (crates/zeris-servidor/src/auth.rs). Quem decide é o servidor. */
export const SENHA_MIN = 10;

const esquema = z
  .object({
    senha_atual: z.string().min(1, "Informe a senha atual."),
    senha_nova: z.string().min(SENHA_MIN, `Use pelo menos ${SENHA_MIN} caracteres.`),
    confirmacao: z.string(),
  })
  .refine((v) => v.senha_nova === v.confirmacao, { path: ["confirmacao"], message: "As senhas não conferem." })
  .refine((v) => v.senha_nova !== v.senha_atual, {
    path: ["senha_nova"],
    message: "Escolha uma senha diferente da atual.",
  });
type Dados = z.infer<typeof esquema>;

export function TelaTrocarSenha() {
  const { data: eu } = useQuery(consultaEu);
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const sair = useSair();
  const form = useForm<Dados>({
    resolver: zodResolver(esquema),
    defaultValues: { senha_atual: "", senha_nova: "", confirmacao: "" },
  });

  const trocar = useMutation({
    mutationFn: ({ senha_atual, senha_nova }: Dados) =>
      chamar(api.POST("/api/v1/eu/senha", { body: { senha_atual, senha_nova } })),
    onSuccess: async (atualizado) => {
      queryClient.setQueryData(chaves.eu, atualizado);
      await navigate({ to: "/" });
    },
  });

  if (!eu) return null;
  const obrigatoria = eu.trocar_senha;
  const erros = form.formState.errors;
  const erroServidor =
    trocar.error instanceof ErroDeRede
      ? "Não foi possível falar com o servidor. Nada foi alterado."
      : trocar.error instanceof ErroApi
        ? trocar.error.message
        : null;

  return (
    <main id="conteudo" className="flex min-h-dvh items-start justify-center bg-superficie px-4 pt-16 md:pt-28">
      <div className="flex w-full max-w-sm flex-col gap-6 rounded-lg border border-borda bg-fundo px-6 py-8">
        <div className="flex flex-col gap-1">
          <h1 className="text-xl font-semibold">Trocar senha</h1>
          <p className="text-texto-suave">{eu.nome}</p>
        </div>
        {obrigatoria && <Aviso tom="info">Por segurança, defina uma senha só sua antes de continuar.</Aviso>}
        <form
          className="flex flex-col gap-4"
          noValidate
          onSubmit={form.handleSubmit((d) => trocar.mutate(d))}
        >
          {/* Ajuda o gerenciador de senhas a associar a senha nova ao login certo. */}
          <input type="text" name="username" autoComplete="username" value={eu.login} readOnly hidden />
          <Campo
            rotulo="Senha atual"
            type="password"
            autoComplete="current-password"
            autoFocus
            erro={erros.senha_atual?.message}
            {...form.register("senha_atual")}
          />
          <Campo
            rotulo="Senha nova"
            type="password"
            autoComplete="new-password"
            dica={`Pelo menos ${SENHA_MIN} caracteres. Uma frase curta é mais fácil de lembrar.`}
            erro={erros.senha_nova?.message}
            {...form.register("senha_nova")}
          />
          <Campo
            rotulo="Repita a senha nova"
            type="password"
            autoComplete="new-password"
            erro={erros.confirmacao?.message}
            {...form.register("confirmacao")}
          />
          <p className="text-sm text-texto-suave">As outras sessões abertas com o seu login serão encerradas.</p>
          <div aria-live="assertive">{erroServidor && <Aviso tom="perigo">{erroServidor}</Aviso>}</div>
          <Botao type="submit" carregando={trocar.isPending}>
            Salvar senha nova
          </Botao>
        </form>
        {obrigatoria ? (
          <Botao variante="fantasma" tamanho="pequeno" onClick={() => sair.mutate()} carregando={sair.isPending}>
            Sair sem trocar
          </Botao>
        ) : (
          <Link to="/" className="text-center text-primaria underline underline-offset-2">
            Voltar
          </Link>
        )}
      </div>
    </main>
  );
}
