import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { ImageUp, KeyRound, Pencil, ShieldCheck, Trash2 } from "lucide-react";
import { useRef, useState } from "react";
import { api, type Aparelho, chamar, type UsuarioSessao } from "@/api/cliente";
import { chaves, consultaEu, consultaMinhasSessoes } from "@/api/consultas";
import { Avatar } from "@/componentes/Avatar";
import { Cabecalho, Linha, Secao } from "@/componentes/config/pecas";
import { ListaAparelhos } from "@/componentes/ListaAparelhos";
import { RecorteFoto } from "@/componentes/RecorteFoto";
import { AreaArquivo } from "@/componentes/ui/arquivo";
import { ItemMenu, Menu } from "@/componentes/ui/menu";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Aviso } from "@/componentes/ui/aviso";
import { mensagemDeErro } from "@/lib/erros";
import { enviarFoto, removerFoto, TIPOS_FOTO, urlFoto } from "@/lib/foto";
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

      <FotoPerfil eu={eu} matiz={preferencias.avatar_matiz} simbolo={preferencias.avatar_simbolo} />

      <Secao titulo="Conta">
        <Linha Icone={ShieldCheck} titulo="Papel">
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
      </div>
    </div>
  );
}

/**
 * Avatar do topo com a foto: o lápis (menu "Trocar foto" / "Remover foto") fica preso na borda inferior direita, e
 * arrastar uma imagem sobre o círculo também troca. A escolha passa pelo recorte antes de enviar.
 */
function FotoPerfil({ eu, matiz, simbolo }: { eu: UsuarioSessao; matiz: number | null; simbolo: string | null }) {
  const queryClient = useQueryClient();
  const avisar = useAvisar();
  const [arquivo, setArquivo] = useState<File | null>(null);
  const [removendo, setRemovendo] = useState(false);
  const seletor = useRef<{ abrir: () => void }>(null);
  const temFoto = !!eu.foto;

  /** Atualiza a foto no cache da sessão (casca, menu e Perfil mudam na hora) e recarrega a lista de usuários. */
  async function adotar(foto: string | null) {
    queryClient.setQueryData<UsuarioSessao>(chaves.eu, (u) => (u ? { ...u, foto } : u));
    await queryClient.invalidateQueries({ queryKey: chaves.usuarios });
  }

  const enviar = useMutation({
    mutationFn: enviarFoto,
    onSuccess: async ({ foto }) => {
      await adotar(foto);
      setArquivo(null);
      avisar("Foto atualizada.");
    },
  });
  const remover = useMutation({
    mutationFn: removerFoto,
    onSuccess: async () => {
      await adotar(null);
      setRemovendo(false);
      avisar("Foto removida.");
    },
  });

  function escolher(f: File) {
    enviar.reset();
    setArquivo(f);
  }

  return (
    <>
      <div data-config="nome" className="flex flex-col items-center gap-3 text-center">
        <div className="relative">
          <AreaArquivo
            accept={TIPOS_FOTO}
            rotuloBotao="Trocar foto"
            recusa="Esse arquivo não serve. Use uma foto JPEG, PNG ou WebP."
            aoEscolher={escolher}
            desativado={remover.isPending}
            controle={seletor}
            envolvente={{ className: "rounded-full ring-2 ring-transparent transition-all duration-200 ease-mola", classeSobre: "scale-105 ring-primaria" }}
          >
            <Avatar nome={eu.nome} login={eu.login} matiz={matiz} simbolo={simbolo} foto={urlFoto(eu.id, eu.foto)} className="size-18 text-2xl" />
          </AreaArquivo>
          <Menu
            rotulo="Foto de perfil"
            className="w-44"
            botao={
              <button
                type="button"
                aria-label="Editar foto"
                className="absolute right-0 bottom-0 grid size-7 place-items-center rounded-full border border-borda bg-superficie text-texto-suave shadow-suave transition-colors hover:text-texto"
              >
                <Pencil aria-hidden className="size-3.5" />
              </button>
            }
          >
            <ItemMenu icone={<ImageUp aria-hidden className="size-4" />} aoEscolher={() => seletor.current?.abrir()}>
              Trocar foto
            </ItemMenu>
            {temFoto && (
              <ItemMenu perigo icone={<Trash2 aria-hidden className="size-4" />} aoEscolher={() => setRemovendo(true)}>
                Remover foto
              </ItemMenu>
            )}
          </Menu>
        </div>
        <div data-config="usuario" className="flex min-w-0 flex-col">
          <span className="font-display text-2xl break-words">{eu.nome}</span>
          <span className="text-texto-fraco">@{eu.login}</span>
        </div>
      </div>
      <Dialogo aberto={arquivo !== null} aoFechar={() => setArquivo(null)} titulo="Ajustar foto">
        {arquivo && (
          <RecorteFoto
            arquivo={arquivo}
            enviando={enviar.isPending}
            erro={enviar.isError ? mensagemDeErro(enviar.error) : null}
            aoConcluir={(foto) => enviar.mutate(foto)}
            aoCancelar={() => setArquivo(null)}
          />
        )}
      </Dialogo>
      <Dialogo aberto={removendo} aoFechar={() => setRemovendo(false)} titulo="Remover a foto?">
        <div className="flex flex-col gap-4">
          <div aria-live="assertive" className="empty:hidden">
            {remover.isError && <Aviso tom="perigo">{mensagemDeErro(remover.error)}</Aviso>}
          </div>
          <div className="flex justify-end gap-2">
            <Botao variante="fantasma" onClick={() => setRemovendo(false)}>
              Cancelar
            </Botao>
            <Botao variante="perigo" carregando={remover.isPending} onClick={() => remover.mutate()}>
              Remover
            </Botao>
          </div>
        </div>
      </Dialogo>
    </>
  );
}
