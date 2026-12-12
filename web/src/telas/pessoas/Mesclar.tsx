// Mesclar cadastros duplicados (F1, fatia 4b; só a Direção): lado a lado, escolha por campo (padrão: o mais recente não
// vazio), contagem do que passa para a que fica e confirmação com motivo. A duplicada vira lápide; não há desfazer.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useSearch } from "@tanstack/react-router";
import { ArrowLeft, ArrowLeftRight, Check, Equal, GitMerge, Lock, Search, TriangleAlert } from "lucide-react";
import { type KeyboardEvent, useMemo, useRef, useState } from "react";
import { consultaEu } from "@/api/consultas";
import { type CampoMescla, type Contagem, consultaPreviaMescla, type Lado, mesclar, type PreviaMescla } from "@/api/mescla";
import { consultaPessoas } from "@/api/pessoas";
import { Avatar } from "@/componentes/Avatar";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { Dialogo } from "@/componentes/ui/dialogo";
import { normalizarBusca } from "@/componentes/ui/seletor";
import { ROTULO_CAMPO_PESSOA } from "@/lib/campos";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";

export type BuscaMesclar = { a?: string | undefined; b?: string | undefined };

const ROTULO_MOVER: Record<keyof Contagem, [string, string]> = {
  vinculos: ["vínculo", "vínculos"],
  documentos: ["documento", "documentos"],
  contatos: ["contato", "contatos"],
  dependentes: ["dependente", "dependentes"],
  ocorrencias: ["ocorrência", "ocorrências"],
  liderancas: ["liderança de equipe", "lideranças de equipe"],
};

/** `/pessoas/mesclar?a=<fica>&b=<duplicada>`; sem `b`, primeiro escolhe a outra pessoa. */
export function TelaMesclar() {
  const busca = useSearch({ strict: false }) as BuscaMesclar;
  const navigate = useNavigate();
  const { data: eu } = useQuery(consultaEu);
  const voltar = (
    <Link
      to="/pessoas"
      className="-ml-2 flex w-fit items-center gap-1.5 rounded-lg px-2 py-1 text-sm font-medium text-texto-suave transition-colors hover:bg-texto/6 hover:text-texto"
    >
      <ArrowLeft aria-hidden className="size-4" />
      Pessoas
    </Link>
  );
  const ir = (s: BuscaMesclar) => void navigate({ to: "/pessoas/mesclar", search: s, replace: true } as never);

  return (
    <div className="flex flex-col gap-6">
      {voltar}
      <div className="flex flex-col gap-1">
        <h1 className="text-3xl font-bold tracking-tight">Mesclar cadastros</h1>
        <p className="max-w-2xl text-texto-suave">
          Para quando a mesma pessoa foi cadastrada duas vezes. Tudo passa para o cadastro que fica; o outro vira um registro só de consulta.
        </p>
      </div>
      {eu && !eu.capacidades.administrar_plataforma ? (
        <Aviso tom="aviso">Só a Direção mescla cadastros.</Aviso>
      ) : !busca.a ? (
        <EscolherOutra titulo="Qual cadastro está duplicado?" exceto={null} aoEscolher={(id) => ir({ a: id })} />
      ) : !busca.b ? (
        <EscolherOutra titulo="Com qual cadastro mesclar?" exceto={busca.a} aoEscolher={(id) => ir({ a: busca.a, b: id })} />
      ) : (
        <LadoALado key={`${busca.a}-${busca.b}`} sobrevivente={busca.a} duplicada={busca.b} aoTrocar={() => ir({ a: busca.b, b: busca.a })} />
      )}
    </div>
  );
}

/** Busca a outra pessoa (todas as visões; sem a que já foi escolhida). */
function EscolherOutra({ titulo, exceto, aoEscolher }: { titulo: string; exceto: string | null; aoEscolher: (id: string) => void }) {
  const [termo, setTermo] = useState("");
  const pessoas = useQuery(consultaPessoas({ visao: "todos" }));
  const lista = useMemo(() => {
    const t = normalizarBusca(termo.trim());
    return (pessoas.data ?? []).filter((l) => l.id !== exceto && (!t || normalizarBusca(`${l.nome} ${l.apelido ?? ""} #${l.matricula ?? ""}`).includes(t))).slice(0, 12);
  }, [pessoas.data, termo, exceto]);
  return (
    <section aria-label={titulo} className="flex max-w-xl flex-col gap-3 rounded-3xl bg-superficie p-5 shadow-suave">
      <h2 className="font-semibold">{titulo}</h2>
      <div className="flex h-10 items-center gap-2 rounded-xl bg-texto/6 px-3 focus-within:bg-texto/10">
        <Search aria-hidden className="size-4 text-texto-fraco" />
        <input
          type="text"
          inputMode="search"
          aria-label="Buscar pessoa"
          placeholder="Nome ou matrícula"
          autoFocus
          value={termo}
          onChange={(e) => setTermo(e.target.value)}
          className="h-full min-w-0 flex-1 bg-transparent outline-none placeholder:text-texto-fraco"
        />
      </div>
      <ul className="flex flex-col gap-0.5">
        {lista.map((l) => (
          <li key={l.id}>
            <button
              type="button"
              onClick={() => aoEscolher(l.id)}
              className="flex w-full items-center gap-3 rounded-xl px-2 py-2 text-left transition-colors hover:bg-texto/6"
            >
              <Avatar nome={l.nome} login={l.id} matiz={null} simbolo={null} className="size-8 text-xs" />
              <span className="flex min-w-0 flex-col">
                <span className="truncate font-medium">{l.nome}</span>
                <span className="truncate text-xs text-texto-fraco">
                  {[l.matricula != null ? `#${l.matricula}` : null, l.cargo?.nome, l.situacao === "desligado" ? "desligada" : null].filter(Boolean).join(" · ") || "—"}
                </span>
              </span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

function LadoALado({ sobrevivente, duplicada, aoTrocar }: { sobrevivente: string; duplicada: string; aoTrocar: () => void }) {
  const previa = useQuery(consultaPreviaMescla(sobrevivente, duplicada));
  const [escolhas, setEscolhas] = useState<Partial<Record<CampoMescla["campo"], Lado>>>({});
  const [confirmando, setConfirmando] = useState(false);

  if (previa.isError) return <Aviso tom="perigo">{mensagemDeErro(previa.error)}</Aviso>;
  if (!previa.data) return <div aria-busy className="esqueleto h-96 rounded-3xl" />;
  const p = previa.data;
  const lado = (c: CampoMescla): Lado => escolhas[c.campo] ?? c.padrao;
  const diferentes = p.campos.filter((c) => !c.iguais);
  const iguais = p.campos.filter((c) => c.iguais);
  const mover = (Object.keys(ROTULO_MOVER) as Array<keyof Contagem>).filter((k) => p.mover[k] > 0);

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-col items-stretch gap-3 md:flex-row md:items-center">
        <CartaoLado titulo="Fica" pessoa={p.sobrevivente} destaque />
        <button
          type="button"
          onClick={aoTrocar}
          aria-label="Trocar qual cadastro fica"
          className="grid size-10 shrink-0 place-items-center self-center rounded-full bg-texto/8 text-texto-suave transition-colors hover:bg-texto/12 hover:text-texto"
        >
          <ArrowLeftRight aria-hidden className="size-4.5" />
        </button>
        <CartaoLado titulo="Duplicada (vira registro só de consulta)" pessoa={p.duplicada} />
      </div>

      {p.bloqueio && (
        <Aviso tom="perigo">
          Não dá para mesclar: {p.bloqueio}
        </Aviso>
      )}

      <section aria-labelledby="campos-mescla" className="flex flex-col gap-2 rounded-3xl bg-superficie p-2 shadow-suave">
        <h2 id="campos-mescla" className="px-3 pt-2 text-xs font-semibold tracking-wide text-texto-fraco uppercase">
          {diferentes.length === 0 ? "Os campos preenchidos são iguais" : `${diferentes.length} ${diferentes.length === 1 ? "campo diferente" : "campos diferentes"}: escolha o que fica`}
        </h2>
        {diferentes.map((c) => (
          <LinhaCampo key={c.campo} campo={c} escolhido={lado(c)} aoEscolher={(l) => setEscolhas((e) => ({ ...e, [c.campo]: l }))} />
        ))}
        {iguais.length > 0 && (
          <p className="flex items-start gap-2 px-3 py-2 text-sm text-texto-suave">
            <Equal aria-hidden className="mt-0.5 size-4 shrink-0" />
            <span>
              {iguais.length} {iguais.length === 1 ? "campo igual" : "campos iguais"} nas duas: {iguais.map((c) => ROTULO_CAMPO_PESSOA[c.campo]).join(", ")}.
            </span>
          </p>
        )}
      </section>

      <section aria-label="O que passa para o cadastro que fica" className="flex flex-col gap-2 rounded-3xl bg-superficie p-5 shadow-suave">
        <h2 className="font-semibold">Passa para {p.sobrevivente.nome}</h2>
        {mover.length ? (
          <ul className="flex flex-wrap gap-2">
            {mover.map((k) => (
              <li key={k} className="rounded-full bg-texto/6 px-3 py-1 text-sm tabular-nums">
                {p.mover[k]} {ROTULO_MOVER[k][p.mover[k] === 1 ? 0 : 1]}
              </li>
            ))}
          </ul>
        ) : (
          <p className="text-texto-suave">Nada além dos campos: a duplicada não tem vínculos, documentos nem ocorrências.</p>
        )}
        <p className="text-sm text-texto-fraco">As matrículas continuam nos vínculos de origem e não são renumeradas.</p>
      </section>

      <div className="flex flex-wrap items-center justify-end gap-3">
        <p className="text-sm text-texto-suave">Não há desfazer automático: confira a prévia.</p>
        <Botao variante="perigo" disabled={!!p.bloqueio} onClick={() => setConfirmando(true)}>
          <GitMerge aria-hidden className="size-4" />
          Mesclar…
        </Botao>
      </div>

      <Confirmar
        aberto={confirmando}
        aoFechar={() => setConfirmando(false)}
        previa={p}
        escolhas={diferentes.filter((c) => lado(c) !== c.padrao).map((c) => ({ campo: c.campo, lado: lado(c) }))}
      />
    </div>
  );
}

function CartaoLado({ titulo, pessoa, destaque }: { titulo: string; pessoa: { id: string; nome: string; matriculas: number[] }; destaque?: boolean }) {
  return (
    <div className={cn("flex flex-1 items-center gap-3 rounded-3xl p-4", destaque ? "bg-primaria-fundo" : "bg-texto/4")}>
      <Avatar nome={pessoa.nome} login={pessoa.id} matiz={null} simbolo={null} className="size-11" />
      <span className="flex min-w-0 flex-col">
        <span className={cn("text-xs font-semibold tracking-wide uppercase", destaque ? "text-primaria" : "text-texto-fraco")}>{titulo}</span>
        <span className="truncate text-lg font-semibold">{pessoa.nome}</span>
        <span className="text-sm text-texto-suave tabular-nums">
          {pessoa.matriculas.length ? pessoa.matriculas.map((m) => `#${m}`).join(" · ") : "sem matrícula"}
        </span>
      </span>
    </div>
  );
}

/** Um campo: dois cartões-rádio lado a lado. Setas trocam de lado. */
function LinhaCampo({ campo, escolhido, aoEscolher }: { campo: CampoMescla; escolhido: Lado; aoEscolher: (l: Lado) => void }) {
  const grupo = useRef<HTMLDivElement>(null);
  const rotulo = ROTULO_CAMPO_PESSOA[campo.campo];
  const protegido = campo.classe !== "geral";
  function teclas(e: KeyboardEvent) {
    if (!["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown"].includes(e.key)) return;
    e.preventDefault();
    const outro: Lado = escolhido === "sobrevivente" ? "duplicada" : "sobrevivente";
    aoEscolher(outro);
    grupo.current?.querySelector<HTMLElement>(`[data-lado=${outro}]`)?.focus();
  }
  const opcao = (l: Lado) => {
    const marcado = escolhido === l;
    const valor = l === "sobrevivente" ? campo.sobrevivente : campo.duplicada;
    return (
      <button
        type="button"
        role="radio"
        aria-checked={marcado}
        data-lado={l}
        tabIndex={marcado ? 0 : -1}
        onClick={() => aoEscolher(l)}
        className={cn(
          "flex min-h-12 flex-1 items-center gap-2.5 rounded-xl px-3 py-2 text-left outline-none transition-colors focus-visible:ring-2 focus-visible:ring-foco",
          marcado ? "bg-primaria-fundo text-texto" : "text-texto-suave hover:bg-texto/6",
        )}
      >
        <span
          aria-hidden
          className={cn("grid size-4.5 shrink-0 place-items-center rounded-full transition-colors", marcado ? "bg-primaria text-sobre-primaria" : "bg-texto/12")}
        >
          {marcado && <Check className="size-3" strokeWidth={3} />}
        </span>
        <span className={cn("min-w-0 break-words", !valor && "text-texto-fraco italic")}>{valor ?? "vazio"}</span>
        {campo.padrao === l && <span className="ml-auto shrink-0 text-xs text-texto-fraco">mais recente</span>}
      </button>
    );
  };
  return (
    <div className="flex flex-col gap-2 rounded-2xl px-3 py-1.5 md:flex-row md:items-center">
      <span className="flex shrink-0 items-center gap-1.5 text-sm font-medium md:w-48">
        {protegido && <Lock aria-label="dado protegido" className="size-3.5 text-aviso" />}
        {rotulo}
      </span>
      <div ref={grupo} role="radiogroup" aria-label={rotulo} onKeyDown={teclas} className="contents">
        {opcao("sobrevivente")}
        {opcao("duplicada")}
      </div>
    </div>
  );
}

function Confirmar({
  aberto,
  aoFechar,
  previa,
  escolhas,
}: {
  aberto: boolean;
  aoFechar: () => void;
  previa: PreviaMescla;
  escolhas: Array<{ campo: CampoMescla["campo"]; lado: Lado }>;
}) {
  const qc = useQueryClient();
  const navigate = useNavigate();
  const avisar = useAvisar();
  const [motivo, setMotivo] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);
  const chave = useRef(crypto.randomUUID());
  const { sobrevivente: s, duplicada: d } = previa;

  async function confirmar() {
    if (!motivo.trim()) return setErro("Informe o motivo.");
    setSalvando(true);
    setErro(null);
    try {
      const r = await mesclar(
        {
          sobrevivente_id: s.id,
          duplicada_id: d.id,
          escolhas,
          motivo: motivo.trim(),
          versao_sobrevivente: s.versao,
          versao_duplicada: d.versao,
        },
        chave.current,
      );
      void qc.invalidateQueries({ queryKey: ["pessoas"] });
      aoFechar();
      avisar(`Cadastros mesclados: ${d.nome} agora está em ${s.nome}.`, "sucesso");
      void navigate({ to: "/pessoas/$id", params: { id: r.sobrevivente_id } });
    } catch (e) {
      // Outra pessoa alterou uma das duas depois da prévia: relê para conferir de novo.
      void qc.invalidateQueries({ queryKey: ["pessoas", "mescla"] });
      setErro(mensagemDeErro(e));
    } finally {
      setSalvando(false);
    }
  }

  return (
    <Dialogo aberto={aberto} aoFechar={aoFechar} titulo="Mesclar cadastros?" descricao={`${d.nome} passa para ${s.nome}.`}>
      <form
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          void confirmar();
        }}
        className="flex flex-col gap-4"
      >
        <p className="flex items-start gap-2 rounded-xl bg-aviso-fundo px-3 py-2.5 text-sm">
          <TriangleAlert aria-hidden className="mt-0.5 size-4 shrink-0 text-aviso" />
          <span>
            {d.nome} vira um registro só de consulta: quem abrir esse cadastro é levado a {s.nome}. Não há desfazer automático.
          </span>
        </p>
        <Campo rotulo="Motivo" data-autofocus autoComplete="off" placeholder="Ex.: cadastrada duas vezes na admissão" value={motivo} onChange={(e) => setMotivo(e.target.value)} />
        {erro && <Aviso tom="perigo">{erro}</Aviso>}
        <div className="flex justify-end gap-2">
          <Botao variante="fantasma" onClick={aoFechar}>
            Cancelar
          </Botao>
          <Botao type="submit" variante="perigo" carregando={salvando}>
            Mesclar
          </Botao>
        </div>
      </form>
    </Dialogo>
  );
}
