import { zodResolver } from "@hookform/resolvers/zod";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { getRouteApi, useNavigate } from "@tanstack/react-router";
import { ChevronDown, ChevronUp } from "lucide-react";
import { useId, useState } from "react";
import { useForm } from "react-hook-form";
import { z } from "zod";
import { api, chamar, ErroApi, ErroDeRede } from "@/api/cliente";
import { chaves, consultaInstalacao } from "@/api/consultas";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { nomeDoDispositivo } from "@/lib/dispositivo";
import { destinoSeguro } from "@/rotas";

const esquema = z.object({
  login: z.string().trim().min(1, "Informe o usuário."),
  senha: z.string().min(1, "Informe a senha."),
});
type Dados = z.infer<typeof esquema>;

const rota = getRouteApi("/entrar");

export function mensagemDeEntrada(e: unknown): string {
  if (e instanceof ErroDeRede) return "Não foi possível falar com o servidor. Confira a internet e o Tailscale.";
  if (e instanceof ErroApi && e.status === 401) return "Usuário ou senha não conferem.";
  if (e instanceof ErroApi && e.status === 429) return "Muitas tentativas seguidas. Espere 15 minutos e tente de novo.";
  return e instanceof Error ? e.message : "Não foi possível entrar.";
}

/** Coluna de apresentação da entrada e da configuração inicial. O nome da instituição vem do banco (D24). */
export function Apresentacao({ instituicao }: { instituicao?: string | null | undefined }) {
  return (
    <section className="flex flex-col justify-center gap-3 bg-primaria px-6 py-8 text-sobre-primaria md:px-12">
      <h1 className="text-2xl font-semibold tracking-wide">ZERIS</h1>
      {instituicao && <p className="text-xl">{instituicao}</p>}
      <p className="max-w-md">Pessoas, documentos e o fechamento do mês num lugar só.</p>
    </section>
  );
}

function EsqueciSenha() {
  const [aberto, setAberto] = useState(false);
  const id = useId();
  const Icone = aberto ? ChevronUp : ChevronDown;
  return (
    <div className="flex flex-col gap-2">
      <button
        type="button"
        className="inline-flex items-center gap-1 self-start text-primaria underline underline-offset-2"
        aria-expanded={aberto}
        aria-controls={id}
        onClick={() => setAberto((a) => !a)}
      >
        Esqueci minha senha
        <Icone aria-hidden className="size-4" />
      </button>
      <div id={id} hidden={!aberto}>
        <Aviso tom="info">
          <p>
            Peça à Direção um link para definir uma senha nova. O ZERIS não envia e-mail: a Direção gera o link em
            Ajustes › Usuários e manda para você, pelo WhatsApp por exemplo.
          </p>
        </Aviso>
      </div>
    </div>
  );
}

export function TelaEntrar() {
  const { voltar } = rota.useSearch();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const { data: instalacao } = useQuery(consultaInstalacao);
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
    <div className="grid min-h-dvh md:grid-cols-2">
      <Apresentacao instituicao={instalacao?.nome_instituicao} />
      <main id="conteudo" className="flex items-start justify-center bg-superficie px-4 py-10 md:items-center">
        <div className="flex w-full max-w-sm flex-col gap-6 rounded-lg border border-borda bg-fundo px-6 py-8">
          <div className="flex flex-col gap-1">
            <h2 className="text-xl font-semibold">Entrar</h2>
            <p className="text-texto-suave">Use o usuário e a senha que você escolheu no convite.</p>
          </div>
          <form className="flex flex-col gap-4" noValidate onSubmit={form.handleSubmit((d) => entrar.mutate(d))}>
            <Campo
              rotulo="Usuário"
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
          <EsqueciSenha />
        </div>
      </main>
    </div>
  );
}
