import { zodResolver } from "@hookform/resolvers/zod";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { Check } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useForm } from "react-hook-form";
import { z } from "zod";
import { api, chamar, eErroApi, type UsuarioSessao } from "@/api/cliente";
import { chaves } from "@/api/consultas";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { nomeDoDispositivo } from "@/lib/dispositivo";
import { mensagemDeErro } from "@/lib/erros";
import {
  campoNome,
  campoSenhaNova,
  campoUsuario,
  erroConfirmacao,
  REGRA_SENHA,
  REGRA_USUARIO,
  senhasConferem,
} from "@/lib/regras";
import { cn } from "@/lib/utils";
import { Apresentacao } from "@/telas/Entrar";

const esquema = z
  .object({
    nome_instituicao: campoNome("Informe o nome da instituição."),
    nome: campoNome("Informe o seu nome."),
    login: campoUsuario,
    senha: campoSenhaNova,
    confirmacao: z.string(),
  })
  .refine(senhasConferem, erroConfirmacao);
type Entrada = z.input<typeof esquema>;
type Dados = z.output<typeof esquema>;

const ETAPAS = ["Boas-vindas", "Instituição", "Sua conta", "Pronto"] as const;

function Etapas({ atual }: { atual: number }) {
  return (
    <ol className="flex flex-wrap gap-x-4 gap-y-1 text-sm" aria-label="Etapas da configuração">
      {ETAPAS.map((nome, i) => (
        <li
          key={nome}
          aria-current={i === atual ? "step" : undefined}
          className={cn("flex items-center gap-1", i === atual ? "font-semibold text-texto" : "text-texto-suave")}
        >
          {i < atual ? <Check aria-hidden className="size-4 text-sucesso" /> : <span aria-hidden>{i + 1}.</span>}
          {nome}
          {i < atual && <span className="sr-only"> (concluída)</span>}
        </li>
      ))}
    </ol>
  );
}

/**
 * Configuração inicial (D24): só existe enquanto a instalação não tem nenhum usuário. Cria a instituição e a
 * primeira conta, com papel Direção, e já entra.
 */
export function TelaInstalacao() {
  const [etapa, setEtapa] = useState(0);
  const [criado, setCriado] = useState<UsuarioSessao | null>(null);
  const titulo = useRef<HTMLHeadingElement>(null);
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const form = useForm<Entrada, unknown, Dados>({
    resolver: zodResolver(esquema),
    defaultValues: { nome_instituicao: "", nome: "", login: "", senha: "", confirmacao: "" },
  });

  // Ao trocar de etapa, o foco vai para o título novo (leitor de tela anuncia onde a pessoa está).
  useEffect(() => {
    if (etapa > 0) titulo.current?.focus();
  }, [etapa]);

  const instalar = useMutation({
    mutationFn: ({ confirmacao: _, ...d }: Dados) =>
      chamar(api.POST("/api/v1/instalacao", { body: { ...d, dispositivo: nomeDoDispositivo() } })),
    onSuccess: (eu, d) => {
      queryClient.clear();
      queryClient.setQueryData(chaves.eu, eu);
      queryClient.setQueryData(chaves.instalacao, { configurada: true, nome_instituicao: d.nome_instituicao });
      setCriado(eu);
      setEtapa(3);
    },
    onError: (e) => {
      if (eErroApi(e, 409, "login_em_uso")) form.setError("login", { message: e.message });
    },
  });

  async function avancar() {
    if (etapa === 1 && !(await form.trigger("nome_instituicao"))) return;
    setEtapa((e) => e + 1);
  }

  const erros = form.formState.errors;
  const jaConfigurada = eErroApi(instalar.error, 409, "instalacao_concluida");
  const erroGeral = instalar.isError && !eErroApi(instalar.error, 409, "login_em_uso") && !jaConfigurada;

  return (
    <div className="grid min-h-dvh md:grid-cols-2">
      <Apresentacao instituicao={etapa === 3 ? form.getValues("nome_instituicao") : null} />
      <main id="conteudo" className="flex items-start justify-center bg-superficie px-4 py-10 md:items-center">
        <div className="flex w-full max-w-md flex-col gap-6 rounded-lg border border-borda bg-fundo px-6 py-8">
          <div className="flex flex-col gap-3">
            <p className="text-sm font-medium text-texto-suave">Configuração inicial</p>
            <Etapas atual={etapa} />
          </div>

          {etapa === 0 && (
            <div className="flex flex-col gap-4">
              <h2 className="text-xl font-semibold">Boas-vindas ao ZERIS</h2>
              <p>
                O ZERIS reúne o cadastro das pessoas, os documentos e o fechamento do mês. Nesta configuração você dá
                nome à instituição e cria a primeira conta, com o papel Direção.
              </p>
              <p className="text-texto-suave">Depois, as outras pessoas entram por convite seu.</p>
              <Botao className="self-start" onClick={() => setEtapa(1)}>
                Começar
              </Botao>
            </div>
          )}

          {(etapa === 1 || etapa === 2) && (
            <form
              noValidate
              className="flex flex-col gap-4"
              onSubmit={(ev) => {
                if (etapa === 1) {
                  ev.preventDefault();
                  void avancar();
                } else void form.handleSubmit((d) => instalar.mutate(d))(ev);
              }}
            >
              {etapa === 1 && (
                <>
                  <h2 ref={titulo} tabIndex={-1} className="text-xl font-semibold outline-none">
                    Instituição
                  </h2>
                  <Campo
                    rotulo="Nome da instituição"
                    dica="Aparece na tela de entrada do ZERIS."
                    autoComplete="organization"
                    erro={erros.nome_instituicao?.message}
                    {...form.register("nome_instituicao")}
                  />
                </>
              )}
              {etapa === 2 && (
                <>
                  <h2 ref={titulo} tabIndex={-1} className="text-xl font-semibold outline-none">
                    Sua conta
                  </h2>
                  <Aviso tom="info">
                    <p>Esta conta terá o papel Direção: vê todos os dados e administra usuários e o sistema.</p>
                  </Aviso>
                  <Campo rotulo="Seu nome" autoComplete="name" erro={erros.nome?.message} {...form.register("nome")} />
                  <Campo
                    rotulo="Usuário"
                    autoComplete="username"
                    autoCapitalize="none"
                    spellCheck={false}
                    dica={REGRA_USUARIO}
                    erro={erros.login?.message}
                    {...form.register("login")}
                  />
                  <Campo
                    rotulo="Senha"
                    type="password"
                    autoComplete="new-password"
                    dica={REGRA_SENHA}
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
                  <div aria-live="assertive" className="empty:hidden">
                    {jaConfigurada && (
                      <Aviso tom="perigo" titulo="Este ZERIS já foi configurado.">
                        <p>
                          Outra pessoa terminou a configuração antes.{" "}
                          <Link to="/entrar" className="underline underline-offset-2">
                            Ir para a entrada
                          </Link>
                        </p>
                      </Aviso>
                    )}
                    {erroGeral && <Aviso tom="perigo">{mensagemDeErro(instalar.error)}</Aviso>}
                  </div>
                </>
              )}
              <div className="flex justify-between gap-2">
                <Botao variante="fantasma" onClick={() => setEtapa((e) => e - 1)} disabled={instalar.isPending}>
                  Voltar
                </Botao>
                <Botao type="submit" carregando={instalar.isPending}>
                  {etapa === 2 ? "Criar conta" : "Continuar"}
                </Botao>
              </div>
            </form>
          )}

          {etapa === 3 && criado && (
            <div className="flex flex-col gap-4">
              <h2 ref={titulo} tabIndex={-1} className="text-xl font-semibold outline-none">
                Tudo pronto
              </h2>
              <Aviso tom="sucesso">
                <p>
                  A instituição está configurada e você já entrou como <strong>{criado.login}</strong>.
                </p>
              </Aviso>
              <p className="text-texto-suave">
                Para dar acesso às outras pessoas, vá em Ajustes › Usuários e use “Convidar pessoa”.
              </p>
              <Botao className="self-start" onClick={() => void navigate({ to: "/" })}>
                Ir para o Início
              </Botao>
            </div>
          )}
        </div>
      </main>
    </div>
  );
}
