import { zodResolver } from "@hookform/resolvers/zod";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { getRouteApi, useNavigate } from "@tanstack/react-router";
import { useForm } from "react-hook-form";
import { z } from "zod";
import { api, chamar, ErroApi, ErroDeRede } from "@/api/cliente";
import { chaves } from "@/api/consultas";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { nomeDoDispositivo } from "@/lib/dispositivo";
import { destinoSeguro } from "@/rotas";

const esquema = z.object({
  login: z.string().trim().min(1, "Informe o login."),
  senha: z.string().min(1, "Informe a senha."),
});
type Dados = z.infer<typeof esquema>;

const rota = getRouteApi("/entrar");

export function mensagemDeEntrada(e: unknown): string {
  if (e instanceof ErroDeRede) return "Não foi possível falar com o servidor. Confira a internet e o Tailscale.";
  if (e instanceof ErroApi && e.status === 401) return "Login ou senha não conferem.";
  if (e instanceof ErroApi && e.status === 429) return "Muitas tentativas seguidas. Espere 15 minutos e tente de novo.";
  return e instanceof Error ? e.message : "Não foi possível entrar.";
}

export function TelaEntrar() {
  const { voltar } = rota.useSearch();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const form = useForm<Dados>({ resolver: zodResolver(esquema), defaultValues: { login: "", senha: "" } });

  const entrar = useMutation({
    mutationFn: (d: Dados) =>
      chamar(api.POST("/api/v1/sessao", { body: { ...d, dispositivo: nomeDoDispositivo() } })),
    onSuccess: async (eu) => {
      queryClient.clear();
      queryClient.setQueryData(chaves.eu, eu);
      await navigate({ href: eu.trocar_senha ? "/trocar-senha" : destinoSeguro(voltar) });
    },
    onError: () => form.setValue("senha", ""),
  });

  const erros = form.formState.errors;
  return (
    <main id="conteudo" className="flex min-h-dvh items-start justify-center bg-superficie px-4 pt-16 md:pt-28">
      <div className="flex w-full max-w-sm flex-col gap-6 rounded-lg border border-borda bg-fundo px-6 py-8">
        <div className="flex flex-col gap-1">
          <h1 className="text-2xl font-semibold tracking-wide">ZERIS</h1>
          <p className="text-texto-suave">Entre com seu login e senha.</p>
        </div>
        <form className="flex flex-col gap-4" noValidate onSubmit={form.handleSubmit((d) => entrar.mutate(d))}>
          <Campo
            rotulo="Login"
            autoComplete="username"
            autoCapitalize="none"
            spellCheck={false}
            autoFocus
            erro={erros.login?.message}
            {...form.register("login")}
          />
          <Campo
            rotulo="Senha"
            type="password"
            autoComplete="current-password"
            erro={erros.senha?.message}
            {...form.register("senha")}
          />
          <div aria-live="assertive">
            {entrar.isError && <Aviso tom="perigo">{mensagemDeEntrada(entrar.error)}</Aviso>}
          </div>
          <Botao type="submit" carregando={entrar.isPending}>
            Entrar
          </Botao>
        </form>
      </div>
    </main>
  );
}
