import { zodResolver } from "@hookform/resolvers/zod";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ChevronRight, CircleCheck, CircleMinus, Mail, MailCheck, Trash2, TriangleAlert, UserPlus } from "lucide-react";
import { type ReactNode, useId, useMemo, useState } from "react";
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
import { Cabecalho } from "@/componentes/config/pecas";
import { LinkCompartilhavel } from "@/componentes/LinkCompartilhavel";
import { ListaAparelhos } from "@/componentes/ListaAparelhos";
import { Avatar } from "@/componentes/Avatar";
import { Aviso } from "@/componentes/ui/aviso";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Dica } from "@/componentes/ui/dica";
import { type Filtro, ItemLista, Lista } from "@/componentes/ui/lista";
import { Opcoes } from "@/componentes/ui/opcoes";
import { Seletor } from "@/componentes/ui/seletor";
import { consultaPessoas } from "@/api/pessoas";
import { ancoraDe } from "@/lib/busca-config";
import { mensagemDeErro } from "@/lib/erros";
import { formatarDataHora, formatarQuando } from "@/lib/formato";
import { DESCRICAO_PAPEL, PAPEIS, ROTULO_PAPEL } from "@/lib/papeis";
import { campoNome } from "@/lib/regras";
import { usePreferencias } from "@/lib/usePreferencias";
import { urlFoto } from "@/lib/foto";
import { cn } from "@/lib/utils";
import { Carregando } from "@/telas/Estados";

const OPCOES_PAPEL = PAPEIS.map((p) => ({ valor: p, rotulo: ROTULO_PAPEL[p], descricao: DESCRICAO_PAPEL[p] }));
const campoPapel = z.enum(["direcao", "administrativo", "consulta"], { message: "Escolha o papel." });

function Situacao({ ativo }: { ativo: boolean }) {
  const Icone = ativo ? CircleCheck : CircleMinus;
  return (
    <span className={cn("inline-flex items-center gap-1.5 text-sm", ativo ? "text-sucesso" : "text-texto-suave")}>
      <Icone aria-hidden className="size-4" />
      {ativo ? "Ativo" : "Desativado"}
    </span>
  );
}

const FILTROS_USUARIO: Filtro<UsuarioResumo>[] = [
  ...PAPEIS.map((p) => ({ id: p, rotulo: ROTULO_PAPEL[p], aceita: (u: UsuarioResumo) => u.ativo && u.papel === p })),
  { id: "desativados", rotulo: "Desativados", aceita: (u) => !u.ativo },
];

/** Ajustes › Usuários (Direção): quem entra, com que papel, e os convites em aberto (D22). */
export function TelaUsuarios() {
  const usuarios = useQuery(consultaUsuarios);
  const [convidando, setConvidando] = useState(false);
  const [selecionado, setSelecionado] = useState<string | null>(null);

  if (usuarios.isError) {
    return eErroApi(usuarios.error, 403) ? (
      <Aviso tom="aviso">Só a Direção gerencia os usuários.</Aviso>
    ) : (
      <Aviso tom="perigo">{mensagemDeErro(usuarios.error)}</Aviso>
    );
  }
  const usuario = usuarios.data?.find((u) => u.id === selecionado) ?? null;

  return (
    <div className="flex flex-col gap-6">
      <Cabecalho titulo="Usuários">
        <Botao tamanho="pequeno" onClick={() => setConvidando(true)} aria-label="Convidar pessoa">
          <UserPlus aria-hidden className="size-3.5" />
          <span className="max-sm:hidden">Convidar pessoa</span>
          <span className="sm:hidden">Convidar</span>
        </Botao>
      </Cabecalho>

      <ListaUsuarios usuarios={usuarios.data} aoGerenciar={setSelecionado} />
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

/** Título de seção das telas (sem cartão nem linha): texto pequeno acima do grupo. */
function TituloSecao({ id, children }: { id: string; children: ReactNode }) {
  return (
    <h3 id={id} className="text-xs font-semibold tracking-wide text-texto-fraco uppercase">
      {children}
    </h3>
  );
}

function ListaUsuarios({
  usuarios,
  aoGerenciar,
}: {
  usuarios: UsuarioResumo[] | undefined;
  aoGerenciar: (id: string) => void;
}) {
  const { data: eu } = useQuery(consultaEu);
  const { preferencias } = usePreferencias();
  const idDetalhe = useId();
  return (
    <section aria-labelledby={`${idDetalhe}-titulo`} data-config={ancoraDe("Pessoas com acesso")} className="flex flex-col gap-2">
      <TituloSecao id={`${idDetalhe}-titulo`}>Pessoas com acesso</TituloSecao>
      <div className="rounded-2xl border border-borda bg-superficie p-2">
        <Lista
          rotulo="Pessoas com acesso"
          itens={usuarios}
          carregando={usuarios === undefined}
          chave={(u) => u.id}
          textoBusca={(u) => `${u.nome} ${u.login}`}
          filtros={FILTROS_USUARIO}
          vazio={<p>Ninguém ainda.</p>}
        >
          {(u) => (
            <button
              type="button"
              onClick={() => aoGerenciar(u.id)}
              aria-label={`Gerenciar ${u.nome}`}
              aria-describedby={`${idDetalhe}-${u.id}`}
              className="w-full rounded-2xl text-left transition-transform duration-200 ease-mola active:scale-99"
            >
              <ItemLista
                inicio={<Avatar
                    nome={u.nome}
                    login={u.login}
                    matiz={u.id === eu?.id ? preferencias.avatar_matiz : null}
                    simbolo={u.id === eu?.id ? preferencias.avatar_simbolo : null}
                    foto={urlFoto(u.id, u.foto)}
                    className="size-10"
                  />}
                titulo={
                  <>
                    {u.nome}
                    {u.id === eu?.id && <span className="font-normal text-texto-suave"> (você)</span>}
                  </>
                }
                detalhe={
                  <span id={`${idDetalhe}-${u.id}`}>
                    {u.login} · {ROTULO_PAPEL[u.papel]}
                    {!u.ativo && " · Desativado"}
                    {u.pessoa && <span className="max-md:hidden"> · ficha de {u.pessoa.nome}</span>}
                    {u.pessoa_desligada && u.ativo && <PessoaDesligada />}
                    <span className="max-md:hidden">
                      {" · "}
                      {u.ultimo_acesso_em ? `último acesso ${formatarQuando(u.ultimo_acesso_em)}` : "nunca entrou"}
                    </span>
                  </span>
                }
                fim={
                  <>
                    <span className="max-sm:hidden">
                      <Situacao ativo={u.ativo} />
                    </span>
                    <ChevronRight aria-hidden className="size-5 shrink-0 text-texto-fraco" />
                  </>
                }
              />
            </button>
          )}
        </Lista>
      </div>
    </section>
  );
}

function ConvitesPendentes() {
  const convites = useQuery(consultaConvites);
  const queryClient = useQueryClient();
  const [confirmando, setConfirmando] = useState<string | null>(null);
  const id = useId();

  const revogar = useMutation({
    mutationFn: (id: string) => chamar(api.DELETE("/api/v1/convites/{id}", { params: { path: { id } } })),
    onSettled: () => {
      setConfirmando(null);
      return queryClient.invalidateQueries({ queryKey: chaves.convites });
    },
  });

  return (
    <section aria-labelledby={id} data-config={ancoraDe("Convites pendentes")} className="flex flex-col gap-2">
      <TituloSecao id={id}>Convites pendentes</TituloSecao>
      <div className="rounded-2xl border border-borda bg-superficie p-2">
        {convites.isError ? (
          <Aviso tom="perigo">{mensagemDeErro(convites.error)}</Aviso>
        ) : (
          <Lista
            rotulo="Convites pendentes"
            itens={convites.data}
            carregando={convites.isPending}
            chave={(c) => c.id}
            vazio={
              <>
                <MailCheck aria-hidden className="size-6 text-texto-fraco" />
                <p>Nenhum convite esperando resposta.</p>
              </>
            }
          >
            {(c) => (
              <ItemConvite
                convite={c}
                confirmando={confirmando === c.id}
                revogando={revogar.isPending && revogar.variables === c.id}
                aoPedirRevogar={() => setConfirmando(c.id)}
                aoCancelar={() => setConfirmando(null)}
                aoRevogar={() => revogar.mutate(c.id)}
              />
            )}
          </Lista>
        )}
        <div aria-live="assertive" className="empty:hidden">
          {revogar.isError && (
            <Aviso tom="perigo" className="mt-3">
              {eErroApi(revogar.error, 409, "link_usado") ? "Esse convite acabou de ser usado." : mensagemDeErro(revogar.error)}
            </Aviso>
          )}
        </div>
      </div>
    </section>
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
    <ItemLista
      inicio={
        <span aria-hidden className="grid size-10 shrink-0 place-items-center rounded-full bg-texto/8 text-texto-suave">
          <Mail className="size-5" />
        </span>
      }
      titulo={
        <>
          {c.nome} <span className="font-normal text-texto-suave">· {ROTULO_PAPEL[c.papel]}</span>
        </>
      }
      detalhe={`${c.criado_por ? `Convidado por ${c.criado_por}` : "Gerado no terminal"} · vale até ${formatarDataHora(c.expira_em)}`}
      fim={
        p.confirmando ? (
          <div className="anima-painel flex items-center gap-1.5" role="group" aria-label={`Revogar o convite de ${c.nome}`}>
            <Botao variante="perigo" tamanho="pequeno" carregando={p.revogando} onClick={p.aoRevogar}>
              Revogar
            </Botao>
            <Botao variante="fantasma" tamanho="pequeno" onClick={p.aoCancelar} disabled={p.revogando}>
              Manter
            </Botao>
          </div>
        ) : (
          <Dica texto="Revogar convite" lado="acima">
            <button
              type="button"
              onClick={p.aoPedirRevogar}
              aria-label={`Revogar o convite de ${c.nome}`}
              className="grid size-9 place-items-center rounded-full text-texto-suave transition-colors hover:bg-perigo-fundo hover:text-perigo"
            >
              <Trash2 aria-hidden className="size-4" />
            </button>
          </Dica>
        )
      }
    />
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
      {/* A Direção já pode; a Consulta não pode receber. */}
      {usuario.papel === "administrativo" && <SecaoPermissoes usuario={usuario} aoAlterar={atualizar} />}
      <SecaoPessoa usuario={usuario} aoAlterar={atualizar} />
      {usuario.ativo && <SecaoRedefinicao usuario={usuario} />}
      {usuario.ativo && <SecaoAparelhos usuario={usuario} />}
      <SecaoSituacao usuario={usuario} souEu={souEu} aoAlterar={atualizar} />
    </>
  );
}

function Secao({ titulo, children }: { titulo: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-3 rounded-2xl bg-texto/4 p-4">
      <h3 className="text-xs font-semibold tracking-wide text-texto-fraco uppercase">{titulo}</h3>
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

function SecaoPermissoes({ usuario, aoAlterar }: { usuario: UsuarioResumo; aoAlterar: (u: UsuarioResumo) => Promise<void> }) {
  const salvar = useMutation({
    mutationFn: (conceder_ajuste: boolean) =>
      chamar(api.PATCH("/api/v1/usuarios/{id}", { params: { path: { id: usuario.id } }, body: { conceder_ajuste } })),
    onSuccess: aoAlterar,
  });
  return (
    <Secao titulo="Permissões">
      <label className="flex items-center gap-2">
        <input
          type="checkbox"
          className="accent-primaria size-4"
          checked={salvar.isPending ? salvar.variables : usuario.conceder_ajuste}
          disabled={salvar.isPending}
          onChange={(e) => salvar.mutate(e.target.checked)}
        />
        Conceder ajuste
      </label>
      {salvar.isError && <Aviso tom="perigo">{mensagemDeErro(salvar.error)}</Aviso>}
    </Secao>
  );
}

/** Aviso para a Direção: a pessoa da ficha foi desligada, mas o acesso continua (desligar não desativa o usuário). */
function PessoaDesligada() {
  return (
    <span className="ml-1.5 inline-flex items-center gap-1 rounded-full bg-aviso/12 px-2 text-xs font-medium text-aviso">
      <TriangleAlert aria-hidden className="size-3" />
      Pessoa desligada
    </span>
  );
}

/** Ficha de pessoa ligada a este acesso (só a Direção muda; o servidor confere). */
function SecaoPessoa({ usuario, aoAlterar }: { usuario: UsuarioResumo; aoAlterar: (u: UsuarioResumo) => Promise<void> }) {
  const atual = usuario.pessoa?.id ?? "";
  const [escolha, setEscolha] = useState(atual);
  const pessoas = useQuery(consultaPessoas({ visao: "todos" }));
  const opcoes = useMemo(() => {
    const lista = (pessoas.data ?? []).map((p) => ({ valor: p.id, rotulo: p.apelido ? `${p.nome} (${p.apelido})` : p.nome }));
    if (usuario.pessoa && !lista.some((o) => o.valor === usuario.pessoa!.id)) lista.unshift({ valor: usuario.pessoa.id, rotulo: usuario.pessoa.nome });
    return [{ valor: "", rotulo: "Sem ficha ligada" }, ...lista.sort((a, b) => a.rotulo.localeCompare(b.rotulo, "pt-BR"))];
  }, [pessoas.data, usuario.pessoa]);
  const salvar = useMutation({
    mutationFn: (pessoa_id: string | null) =>
      chamar(api.PUT("/api/v1/usuarios/{id}/pessoa", { params: { path: { id: usuario.id } }, body: { pessoa_id } })),
    onSuccess: aoAlterar,
  });
  return (
    <Secao titulo="Ficha da pessoa">
      <p className="text-sm text-texto-suave">
        A foto do acesso passa a ser a da pessoa.
      </p>
      {usuario.pessoa_desligada && (
        <Aviso tom="aviso" titulo="Pessoa desligada, acesso ativo">
          <p>Desligar a pessoa não desativa o acesso. Se ela não deve mais entrar, desative o acesso abaixo.</p>
        </Aviso>
      )}
      <div className="flex flex-wrap items-end gap-2">
        <Seletor rotulo="Pessoa" opcoes={opcoes} valor={escolha} aoMudar={setEscolha} busca className="min-w-0 flex-1" />
        <Botao
          variante="secundaria"
          carregando={salvar.isPending}
          disabled={escolha === atual}
          onClick={() => {
            salvar.reset();
            salvar.mutate(escolha || null);
          }}
        >
          {escolha ? "Ligar" : "Desligar da ficha"}
        </Botao>
      </div>
      <div aria-live="polite" className="empty:hidden">
        {pessoas.isError && <Aviso tom="perigo">{mensagemDeErro(pessoas.error)}</Aviso>}
        {salvar.isError && <Aviso tom="perigo">{mensagemDeErro(salvar.error)}</Aviso>}
        {salvar.isSuccess && escolha === atual && <Aviso tom="sucesso">{atual ? `Ligado à ficha de ${usuario.pessoa?.nome}.` : "Sem ficha ligada."}</Aviso>}
      </div>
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
          <p className="text-texto-suave">Os aparelhos dela saem da conta.</p>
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
        <p className="text-texto-suave">Conta desativada.</p>
        <div aria-live="assertive" className="empty:hidden">{erro}</div>
        <Botao variante="secundaria" className="self-start" carregando={alterar.isPending} onClick={() => alterar.mutate(true)}>
          Reativar conta
        </Botao>
      </Secao>
    );
  }
  return (
    <Secao titulo="Acesso">
      <p className="text-texto-suave">Tira o acesso na hora.</p>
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
