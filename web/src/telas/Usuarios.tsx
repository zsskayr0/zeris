import { zodResolver } from "@hookform/resolvers/zod";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { CircleCheck, CircleMinus, Settings2, UserPlus } from "lucide-react";
import { type ReactNode, useState } from "react";
import { useForm } from "react-hook-form";
import { z } from "zod";
import {
  type Aparelho,
  api,
  chamar,
  type ConvitePendente,
  eErroApi,
  type LinkCriado,
  type UsuarioResumo,
} from "@/api/cliente";
import { chaves, consultaConvites, consultaEu, consultaSessoesDoUsuario, consultaUsuarios } from "@/api/consultas";
import { LinkCompartilhavel } from "@/componentes/LinkCompartilhavel";
import { ListaAparelhos } from "@/componentes/ListaAparelhos";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { Cartao } from "@/componentes/ui/cartao";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Opcoes } from "@/componentes/ui/opcoes";
import { mensagemDeErro } from "@/lib/erros";
import { formatarDataHora, formatarQuando } from "@/lib/formato";
import { DESCRICAO_PAPEL, PAPEIS, ROTULO_PAPEL } from "@/lib/papeis";
import { campoNome } from "@/lib/regras";
import { Carregando } from "@/telas/Estados";

const OPCOES_PAPEL = PAPEIS.map((p) => ({ valor: p, rotulo: ROTULO_PAPEL[p], descricao: DESCRICAO_PAPEL[p] }));
const campoPapel = z.enum(["direcao", "administrativo", "consulta"], { message: "Escolha o papel." });

function Situacao({ ativo }: { ativo: boolean }) {
  const Icone = ativo ? CircleCheck : CircleMinus;
  return (
    <span className={ativo ? "inline-flex items-center gap-1.5 text-sucesso" : "inline-flex items-center gap-1.5 text-texto-suave"}>
      <Icone aria-hidden className="size-4" />
      {ativo ? "Ativo" : "Desativado"}
    </span>
  );
}

/** Ajustes › Usuários (Direção): quem entra, com que papel, e os convites em aberto (D22). */
export function TelaUsuarios() {
  const usuarios = useQuery(consultaUsuarios);
  const [convidando, setConvidando] = useState(false);
  const [selecionado, setSelecionado] = useState<string | null>(null);

  if (usuarios.isPending) return <Carregando />;
  if (usuarios.isError) {
    return eErroApi(usuarios.error, 403) ? (
      <Aviso tom="aviso">Só a Direção gerencia os usuários.</Aviso>
    ) : (
      <Aviso tom="perigo">{mensagemDeErro(usuarios.error)}</Aviso>
    );
  }
  const usuario = usuarios.data.find((u) => u.id === selecionado) ?? null;

  return (
    <div className="flex max-w-5xl flex-col gap-6">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div className="flex flex-col gap-1">
          <h1 className="font-display text-3xl font-bold tracking-tight">Usuários</h1>
          <p className="text-texto-suave">Quem entra no ZERIS e com que papel. Pessoas novas entram por convite.</p>
        </div>
        <Botao onClick={() => setConvidando(true)}>
          <UserPlus aria-hidden className="size-4" />
          Convidar pessoa
        </Botao>
      </div>

      <TabelaUsuarios usuarios={usuarios.data} aoGerenciar={setSelecionado} />
      <ConvitesPendentes />

      <DialogoConvidar aberto={convidando} aoFechar={() => setConvidando(false)} />
      <Dialogo
        aberto={usuario !== null}
        aoFechar={() => setSelecionado(null)}
        titulo={usuario?.nome ?? ""}
        descricao={usuario ? `Usuário ${usuario.login}` : undefined}
      >
        {usuario && <GerenciarUsuario usuario={usuario} />}
      </Dialogo>
    </div>
  );
}

function TabelaUsuarios({ usuarios, aoGerenciar }: { usuarios: UsuarioResumo[]; aoGerenciar: (id: string) => void }) {
  const { data: eu } = useQuery(consultaEu);
  return (
    <Cartao titulo="Pessoas com acesso">
      <div className="overflow-x-auto">
        <table className="w-full text-left">
          <thead className="text-sm text-texto-suave">
            <tr>
              <th scope="col" className="py-2 pr-3 md:pr-4 font-medium">Nome</th>
              <th scope="col" className="hidden py-2 pr-3 md:pr-4 font-medium md:table-cell">Usuário</th>
              <th scope="col" className="py-2 pr-3 md:pr-4 font-medium">Papel</th>
              <th scope="col" className="py-2 pr-3 md:pr-4 font-medium">Situação</th>
              <th scope="col" className="hidden py-2 pr-3 md:pr-4 font-medium md:table-cell">Último acesso</th>
              <th scope="col" className="hidden py-2 pr-3 md:pr-4 font-medium md:table-cell">Aparelhos</th>
              <th scope="col" className="py-2 font-medium">
                <span className="sr-only">Ações</span>
              </th>
            </tr>
          </thead>
          <tbody className="divide-y divide-borda">
            {usuarios.map((u) => (
              <tr key={u.id}>
                <td className="py-2 pr-3 md:pr-4">
                  <span className="font-medium">{u.nome}</span>
                  {u.id === eu?.id && <span className="text-texto-suave"> (você)</span>}
                  <span className="block text-sm text-texto-suave md:hidden">{u.login}</span>
                </td>
                <td className="hidden py-2 pr-3 md:pr-4 md:table-cell">{u.login}</td>
                <td className="py-2 pr-3 md:pr-4">{ROTULO_PAPEL[u.papel]}</td>
                <td className="py-2 pr-3 md:pr-4">
                  <Situacao ativo={u.ativo} />
                </td>
                <td className="hidden py-2 pr-3 md:pr-4 tabular-nums md:table-cell">
                  {u.ultimo_acesso_em ? formatarQuando(u.ultimo_acesso_em) : <span className="text-texto-suave">nunca</span>}
                </td>
                <td className="hidden py-2 pr-3 md:pr-4 tabular-nums md:table-cell">{u.sessoes_ativas}</td>
                <td className="py-2 text-right">
                  <Botao variante="secundaria" tamanho="pequeno" className="max-md:px-2" onClick={() => aoGerenciar(u.id)} aria-label={`Gerenciar ${u.nome}`}>
                    {/* No celular, só o ícone: a coluna não cabe na tela de 375 px. */}
                    <Settings2 aria-hidden className="size-4 md:hidden" />
                    <span className="hidden md:inline">Gerenciar</span>
                  </Botao>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </Cartao>
  );
}

function ConvitesPendentes() {
  const convites = useQuery(consultaConvites);
  const queryClient = useQueryClient();
  const [confirmando, setConfirmando] = useState<string | null>(null);

  const revogar = useMutation({
    mutationFn: (id: string) => chamar(api.DELETE("/api/v1/convites/{id}", { params: { path: { id } } })),
    onSettled: () => {
      setConfirmando(null);
      return queryClient.invalidateQueries({ queryKey: chaves.convites });
    },
  });

  return (
    <Cartao titulo="Convites pendentes">
      {convites.isPending ? (
        <Carregando />
      ) : convites.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(convites.error)}</Aviso>
      ) : convites.data.length === 0 ? (
        <p className="text-texto-suave">Nenhum convite esperando resposta.</p>
      ) : (
        <ul className="flex flex-col divide-y divide-borda">
          {convites.data.map((c) => (
            <ItemConvite
              key={c.id}
              convite={c}
              confirmando={confirmando === c.id}
              revogando={revogar.isPending && revogar.variables === c.id}
              aoPedirRevogar={() => setConfirmando(c.id)}
              aoCancelar={() => setConfirmando(null)}
              aoRevogar={() => revogar.mutate(c.id)}
            />
          ))}
        </ul>
      )}
      <div aria-live="assertive" className="empty:hidden">
        {revogar.isError && (
          <Aviso tom="perigo" className="mt-3">
            {eErroApi(revogar.error, 409, "link_usado") ? "Esse convite acabou de ser usado." : mensagemDeErro(revogar.error)}
          </Aviso>
        )}
      </div>
    </Cartao>
  );
}

function ItemConvite(p: {
  convite: ConvitePendente;
  confirmando: boolean;
  revogando: boolean;
  aoPedirRevogar: () => void;
  aoCancelar: () => void;
  aoRevogar: () => void;
}) {
  const c = p.convite;
  return (
    <li className="flex flex-wrap items-center gap-3 py-2">
      <div className="flex min-w-0 flex-1 flex-col">
        <span className="font-medium">
          {c.nome} <span className="font-normal text-texto-suave">· {ROTULO_PAPEL[c.papel]}</span>
        </span>
        <span className="text-sm text-texto-suave">
          {c.criado_por ? `Convidado por ${c.criado_por}` : "Gerado no terminal"} em {formatarDataHora(c.criado_em)} ·
          vale até {formatarDataHora(c.expira_em)}
        </span>
      </div>
      {p.confirmando ? (
        <div className="flex flex-wrap items-center gap-2" role="group" aria-label={`Revogar o convite de ${c.nome}`}>
          <span className="text-sm">O link deixa de valer.</span>
          <Botao variante="perigo" tamanho="pequeno" carregando={p.revogando} onClick={p.aoRevogar}>
            Revogar
          </Botao>
          <Botao variante="fantasma" tamanho="pequeno" onClick={p.aoCancelar} disabled={p.revogando}>
            Manter
          </Botao>
        </div>
      ) : (
        <Botao variante="secundaria" tamanho="pequeno" onClick={p.aoPedirRevogar} aria-label={`Revogar o convite de ${c.nome}`}>
          Revogar
        </Botao>
      )}
    </li>
  );
}

const esquemaConvite = z.object({ nome: campoNome("Informe o nome da pessoa."), papel: campoPapel });
type DadosConvite = z.infer<typeof esquemaConvite>;

function DialogoConvidar({ aberto, aoFechar }: { aberto: boolean; aoFechar: () => void }) {
  return (
    <Dialogo
      aberto={aberto}
      aoFechar={aoFechar}
      titulo="Convidar pessoa"
      descricao="A pessoa recebe um link para escolher o próprio usuário e a senha."
    >
      <FormularioConvite aoFechar={aoFechar} />
    </Dialogo>
  );
}

function FormularioConvite({ aoFechar }: { aoFechar: () => void }) {
  const queryClient = useQueryClient();
  const form = useForm<DadosConvite>({ resolver: zodResolver(esquemaConvite), defaultValues: { nome: "" } });
  const criar = useMutation({
    mutationFn: (d: DadosConvite) => chamar(api.POST("/api/v1/convites", { body: d })),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: chaves.convites }),
  });

  if (criar.data) {
    const nome = criar.variables?.nome ?? "";
    return (
      <>
        <p>
          Convite para <strong>{nome}</strong> criado. Mande o link para a pessoa.
        </p>
        <LinkCompartilhavel
          link={criar.data.link}
          expiraEm={criar.data.expira_em}
          mensagem={`Olá, ${nome}! Este é o seu convite para entrar no ZERIS. O link é só seu e vale até ${formatarDataHora(criar.data.expira_em)}:`}
        />
        <Botao className="self-end" onClick={aoFechar}>
          Concluir
        </Botao>
      </>
    );
  }

  const erros = form.formState.errors;
  return (
    <form className="flex flex-col gap-4" noValidate onSubmit={form.handleSubmit((d) => criar.mutate(d))}>
      <Campo rotulo="Nome da pessoa" data-autofocus autoComplete="off" erro={erros.nome?.message} {...form.register("nome")} />
      <Opcoes legenda="Papel" opcoes={OPCOES_PAPEL} erro={erros.papel?.message} {...form.register("papel")} />
      <div aria-live="assertive" className="empty:hidden">
        {criar.isError && <Aviso tom="perigo">{mensagemDeErro(criar.error)}</Aviso>}
      </div>
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar} disabled={criar.isPending}>
          Cancelar
        </Botao>
        <Botao type="submit" carregando={criar.isPending}>
          Gerar link de convite
        </Botao>
      </div>
    </form>
  );
}

const esquemaUsuario = z.object({ nome: campoNome("Informe o nome."), papel: campoPapel });
type DadosUsuario = z.infer<typeof esquemaUsuario>;

/** Ações sobre uma pessoa: dados e papel, link de redefinição, aparelhos e desativar/reativar. */
function GerenciarUsuario({ usuario }: { usuario: UsuarioResumo }) {
  const queryClient = useQueryClient();
  const { data: eu } = useQuery(consultaEu);
  const souEu = eu?.id === usuario.id;

  const atualizar = async (alterado: UsuarioResumo) => {
    queryClient.setQueryData(chaves.usuarios, (lista: UsuarioResumo[] | undefined) =>
      lista?.map((u) => (u.id === alterado.id ? alterado : u)),
    );
    await queryClient.invalidateQueries({ queryKey: chaves.usuarios });
    if (souEu) await queryClient.invalidateQueries({ queryKey: chaves.eu });
  };

  return (
    <>
      <div className="flex items-center gap-3">
        <Situacao ativo={usuario.ativo} />
        <span className="text-sm text-texto-suave">Desde {formatarDataHora(usuario.criado_em)}</span>
      </div>
      <SecaoDados usuario={usuario} aoAlterar={atualizar} />
      {usuario.ativo && <SecaoRedefinicao usuario={usuario} />}
      {usuario.ativo && <SecaoAparelhos usuario={usuario} />}
      <SecaoSituacao usuario={usuario} souEu={souEu} aoAlterar={atualizar} />
    </>
  );
}

function Secao({ titulo, children }: { titulo: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-3 border-t border-borda pt-4">
      <h3 className="font-semibold">{titulo}</h3>
      {children}
    </section>
  );
}

function SecaoDados({ usuario, aoAlterar }: { usuario: UsuarioResumo; aoAlterar: (u: UsuarioResumo) => Promise<void> }) {
  const form = useForm<DadosUsuario>({
    resolver: zodResolver(esquemaUsuario),
    values: { nome: usuario.nome, papel: usuario.papel },
  });
  const salvar = useMutation({
    mutationFn: (d: DadosUsuario) =>
      chamar(api.PATCH("/api/v1/usuarios/{id}", { params: { path: { id: usuario.id } }, body: d })),
    onSuccess: aoAlterar,
  });
  const erros = form.formState.errors;
  return (
    <Secao titulo="Nome e papel">
      <form
        className="flex flex-col gap-4"
        noValidate
        onSubmit={form.handleSubmit((d) => {
          salvar.reset();
          salvar.mutate(d);
        })}
      >
        <Campo rotulo="Nome" autoComplete="off" erro={erros.nome?.message} {...form.register("nome")} />
        <Opcoes legenda="Papel" opcoes={OPCOES_PAPEL} erro={erros.papel?.message} {...form.register("papel")} />
        <div aria-live="polite" className="empty:hidden">
          {salvar.isError && (
            <Aviso tom="perigo" titulo={eErroApi(salvar.error, 409, "ultima_direcao") ? "Não dá para tirar a última Direção." : undefined}>
              <p>{mensagemDeErro(salvar.error)}</p>
            </Aviso>
          )}
          {salvar.isSuccess && !form.formState.isDirty && <Aviso tom="sucesso">Alterações salvas.</Aviso>}
        </div>
        <Botao type="submit" className="self-start" carregando={salvar.isPending} disabled={!form.formState.isDirty}>
          Salvar alterações
        </Botao>
      </form>
    </Secao>
  );
}

function SecaoRedefinicao({ usuario }: { usuario: UsuarioResumo }) {
  const gerar = useMutation({
    mutationFn: (): Promise<LinkCriado> =>
      chamar(api.POST("/api/v1/usuarios/{id}/redefinicao", { params: { path: { id: usuario.id } } })),
  });
  return (
    <Secao titulo="Senha esquecida">
      {gerar.data ? (
        <LinkCompartilhavel
          link={gerar.data.link}
          expiraEm={gerar.data.expira_em}
          mensagem={`Olá, ${usuario.nome}! Use este link para definir uma senha nova no ZERIS. Ele vale até ${formatarDataHora(gerar.data.expira_em)}:`}
        />
      ) : (
        <>
          <p className="text-texto-suave">
            Gere um link para a pessoa definir uma senha nova. Um link anterior, se houver, deixa de valer. Quando ela
            usar o link, os aparelhos conectados saem da conta.
          </p>
          <div aria-live="assertive" className="empty:hidden">
            {gerar.isError && <Aviso tom="perigo">{mensagemDeErro(gerar.error)}</Aviso>}
          </div>
          <Botao variante="secundaria" className="self-start" carregando={gerar.isPending} onClick={() => gerar.mutate()}>
            Gerar link de senha nova
          </Botao>
        </>
      )}
    </Secao>
  );
}

function SecaoAparelhos({ usuario }: { usuario: UsuarioResumo }) {
  const queryClient = useQueryClient();
  const sessoes = useQuery(consultaSessoesDoUsuario(usuario.id));
  const encerrar = useMutation({
    mutationFn: (a: Aparelho) =>
      chamar(
        api.DELETE("/api/v1/usuarios/{id}/sessoes/{sid}", { params: { path: { id: usuario.id, sid: a.id } } }),
      ),
    onSettled: () =>
      Promise.all([
        queryClient.invalidateQueries({ queryKey: chaves.sessoesDoUsuario(usuario.id) }),
        queryClient.invalidateQueries({ queryKey: chaves.usuarios, exact: true }),
      ]),
  });
  return (
    <Secao titulo="Aparelhos conectados">
      {sessoes.isPending ? (
        <Carregando />
      ) : sessoes.isError ? (
        <Aviso tom="perigo">{mensagemDeErro(sessoes.error)}</Aviso>
      ) : (
        <ListaAparelhos
          aparelhos={sessoes.data}
          rotuloAtual={null}
          encerrando={encerrar.isPending ? (encerrar.variables?.id ?? null) : null}
          aoEncerrar={(a) => encerrar.mutate(a)}
        />
      )}
      <div aria-live="assertive" className="empty:hidden">
        {encerrar.isError && <Aviso tom="perigo">{mensagemDeErro(encerrar.error)}</Aviso>}
      </div>
    </Secao>
  );
}

function SecaoSituacao({
  usuario,
  souEu,
  aoAlterar,
}: {
  usuario: UsuarioResumo;
  souEu: boolean;
  aoAlterar: (u: UsuarioResumo) => Promise<void>;
}) {
  const [confirmando, setConfirmando] = useState(false);
  const alterar = useMutation({
    mutationFn: (ativo: boolean) =>
      chamar(api.PATCH("/api/v1/usuarios/{id}", { params: { path: { id: usuario.id } }, body: { ativo } })),
    onSuccess: aoAlterar,
    onSettled: () => setConfirmando(false),
  });
  const erro = alterar.isError && (
    <Aviso tom="perigo">
      <p>{mensagemDeErro(alterar.error)}</p>
    </Aviso>
  );

  if (!usuario.ativo) {
    return (
      <Secao titulo="Acesso">
        <p className="text-texto-suave">
          A conta está desativada. Ao reativar, a pessoa volta a entrar com a senha que já tinha; se não lembrar, gere
          um link de senha nova.
        </p>
        <div aria-live="assertive" className="empty:hidden">{erro}</div>
        <Botao variante="secundaria" className="self-start" carregando={alterar.isPending} onClick={() => alterar.mutate(true)}>
          Reativar conta
        </Botao>
      </Secao>
    );
  }
  return (
    <Secao titulo="Acesso">
      <p className="text-texto-suave">
        Desativar tira o acesso na hora: encerra os aparelhos conectados e cancela os links pendentes da pessoa. O
        histórico dela continua guardado, e a conta pode ser reativada.
      </p>
      {souEu && <Aviso tom="aviso">Esta é a sua conta. Se desativar, você sai do ZERIS agora.</Aviso>}
      <div aria-live="assertive" className="empty:hidden">{erro}</div>
      {confirmando ? (
        <div className="flex flex-wrap items-center gap-2" role="group" aria-label="Confirmar desativação">
          <Botao variante="perigo" carregando={alterar.isPending} onClick={() => alterar.mutate(false)}>
            Desativar {usuario.nome.split(" ")[0]}
          </Botao>
          <Botao variante="fantasma" onClick={() => setConfirmando(false)} disabled={alterar.isPending}>
            Manter ativa
          </Botao>
        </div>
      ) : (
        <Botao variante="secundaria" className="self-start" onClick={() => setConfirmando(true)}>
          Desativar conta
        </Botao>
      )}
    </Secao>
  );
}
