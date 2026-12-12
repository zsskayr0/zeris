import { zodResolver } from "@hookform/resolvers/zod";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useForm } from "react-hook-form";
import { z } from "zod";
import { api, chamar, ErroApi, ErroDeRede } from "@/api/cliente";
import { chaves, consultaEu, consultaInstalacao } from "@/api/consultas";
import { PalcoEntrada } from "@/componentes/PalcoEntrada";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { campoSenhaNova } from "@/lib/regras";
import { useSair } from "@/telas/Casca";


const esquema = z
  .object({
    senha_atual: z.string().min(1, "Informe a senha atual."),
    senha_nova: campoSenhaNova,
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
  const { data: instalacao } = useQuery(consultaInstalacao);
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
      const vinhaDaConta = !eu?.trocar_senha;
      queryClient.setQueryData(chaves.eu, atualizado);
      void queryClient.invalidateQueries({ queryKey: chaves.minhasSessoes });
      await navigate({ to: "/", search: vinhaDaConta ? { config: "perfil" } : {} });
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
    <PalcoEntrada instituicao={instalacao?.nome_instituicao}>
      <div className="flex flex-col gap-6">
        <div className="flex flex-col gap-1 text-center">
          <h1 className="text-2xl font-semibold">Trocar senha</h1>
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
          <p className="text-sm text-texto-suave">Os outros aparelhos saem da conta.</p>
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
          <Link to="/" search={{ config: "perfil" }} className="self-center font-medium text-primaria underline underline-offset-2">
            Voltar para o Perfil
          </Link>
        )}
      </div>
    </PalcoEntrada>
  );
}
