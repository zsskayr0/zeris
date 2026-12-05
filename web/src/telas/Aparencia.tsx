import { useQuery } from "@tanstack/react-query";
import { Check, FileText, Minus, Moon, Plus, RotateCcw, Sparkles, Sun, SunMoon } from "lucide-react";
import { type CSSProperties, type ReactNode, useId } from "react";
import { consultaEu } from "@/api/consultas";
import { Avatar } from "@/componentes/Avatar";
import { SIMBOLOS } from "@/componentes/simbolos";
import { Botao } from "@/componentes/ui/botao";
import { Interruptor } from "@/componentes/ui/interruptor";
import { ItemLista } from "@/componentes/ui/lista";
import { Segmentos } from "@/componentes/ui/segmentos";
import { Seletor } from "@/componentes/ui/seletor";
import {
  type Densidade,
  FONTES,
  matizDoLogin,
  type Movimento,
  PADRAO,
  type TamanhoTexto,
  type Tema,
} from "@/lib/preferencias";
import { ROTULO_PAPEL } from "@/lib/papeis";
import { usePreferencias } from "@/lib/usePreferencias";
import { cn } from "@/lib/utils";

const TEMAS: ReadonlyArray<{ valor: Tema; rotulo: string; icone: ReactNode }> = [
  { valor: "escuro", rotulo: "Escuro", icone: <Moon aria-hidden className="size-4" /> },
  { valor: "claro", rotulo: "Claro", icone: <Sun aria-hidden className="size-4" /> },
  { valor: "sistema", rotulo: "Automático", icone: <SunMoon aria-hidden className="size-4" /> },
];
const TAMANHOS: ReadonlyArray<{ valor: TamanhoTexto; rotulo: string }> = [
  { valor: "pequeno", rotulo: "Pequeno" },
  { valor: "normal", rotulo: "Normal" },
  { valor: "grande", rotulo: "Grande" },
  { valor: "maior", rotulo: "Maior" },
];
const DENSIDADES: ReadonlyArray<{ valor: Densidade; rotulo: string }> = [
  { valor: "confortavel", rotulo: "Confortável" },
  { valor: "compacta", rotulo: "Compacta" },
];
const MOVIMENTOS: ReadonlyArray<{ valor: Movimento; rotulo: string }> = [
  { valor: "sistema", rotulo: "Automático" },
  { valor: "completo", rotulo: "Completo" },
  { valor: "reduzido", rotulo: "Reduzido" },
];

/** Cores prontas (matiz OKLCH); a régua cobre o círculo inteiro, 0–359. */
export const CORES = [
  { matiz: 184, nome: "Verde-água" },
  { matiz: 230, nome: "Azul" },
  { matiz: 270, nome: "Índigo" },
  { matiz: 305, nome: "Violeta" },
  { matiz: 345, nome: "Rosa" },
  { matiz: 25, nome: "Coral" },
  { matiz: 65, nome: "Âmbar" },
  { matiz: 140, nome: "Verde" },
] as const;

function nomeDaCor(matiz: number): string {
  return CORES.find((c) => c.matiz === matiz)?.nome ?? `Matiz ${matiz}°`;
}

const OPCOES_FONTE = FONTES.map((f) => ({
  valor: f.id as string,
  rotulo: f.nome,
  descricao: f.id === "padrao" ? "Padrão" : f.id === "sistema" ? "A do aparelho" : f.id === "legivel" ? "Para leitura difícil" : undefined,
  estilo: { fontFamily: `${f.familia}, system-ui` },
}));

/** Configurações › Aparência: tudo vale na hora, no ZERIS inteiro; a prévia ao lado mostra o efeito junto. */
export function TelaAparencia() {
  const { preferencias: p, mudar } = usePreferencias();
  const { data: eu } = useQuery(consultaEu);

  return (
    <div className="flex flex-col gap-8">
      <div className="flex items-center justify-between gap-4">
        <h2 className="text-2xl font-bold tracking-tight">Aparência</h2>
        <Botao variante="fantasma" onClick={() => mudar(PADRAO)}>
          <RotateCcw aria-hidden className="size-4" />
          Restaurar padrão
        </Botao>
      </div>
      <div className="grid items-start gap-8 lg:grid-cols-5">
        <div className="flex flex-col gap-8 lg:col-span-3">
          <Grupo titulo="Avatar">
            <div className="flex items-center gap-4">
              {eu && (
                <Avatar
                  nome={eu.nome}
                  login={eu.login}
                  matiz={p.avatar_matiz}
                  simbolo={p.avatar_simbolo}
                  className="size-16 text-2xl"
                />
              )}
              <div className="flex min-w-0 flex-col">
                <span className="truncate text-lg font-semibold">{eu?.nome}</span>
                <span className="truncate text-texto-suave">{eu?.login}</span>
              </div>
            </div>
            <Linha rotulo="Cor do avatar">
              <Escolhas rotulo="Cor do avatar">
                <Escolha rotulo="Automática" ativa={p.avatar_matiz === null} aoEscolher={() => mudar({ avatar_matiz: null })}>
                  {/* A cor que o ZERIS deriva do usuário, com um selo de "automático". */}
                  <span
                    className="avatar grid size-9 place-items-center rounded-full"
                    style={{ "--avatar-matiz": matizDoLogin(eu?.login ?? "") } as CSSProperties}
                  >
                    <Sparkles aria-hidden className="size-4" />
                  </span>
                </Escolha>
                {CORES.map((c) => (
                  <Escolha key={c.matiz} rotulo={c.nome} ativa={p.avatar_matiz === c.matiz} aoEscolher={() => mudar({ avatar_matiz: c.matiz })}>
                    <span className="avatar block size-9 rounded-full" style={{ "--avatar-matiz": c.matiz } as CSSProperties} />
                  </Escolha>
                ))}
              </Escolhas>
            </Linha>
            <Linha rotulo="Símbolo">
              <Escolhas rotulo="Símbolo do avatar">
                <Escolha rotulo="Iniciais" ativa={p.avatar_simbolo === null} aoEscolher={() => mudar({ avatar_simbolo: null })}>
                  <span className="grid size-9 place-items-center rounded-full bg-texto/8 text-sm font-semibold">Aa</span>
                </Escolha>
                {SIMBOLOS.map(({ id, nome, Icone }) => (
                  <Escolha key={id} rotulo={nome} ativa={p.avatar_simbolo === id} aoEscolher={() => mudar({ avatar_simbolo: id })}>
                    <span className="grid size-9 place-items-center rounded-full bg-texto/8">
                      <Icone aria-hidden className="size-4.5" />
                    </span>
                  </Escolha>
                ))}
              </Escolhas>
            </Linha>
          </Grupo>

          <Grupo titulo="Cores">
            <Linha rotulo="Tema">
              <Segmentos rotulo="Tema" opcoes={TEMAS} valor={p.tema} aoMudar={(tema) => mudar({ tema })} className="w-full sm:w-auto" />
            </Linha>
            <Linha rotulo="Destaque" valor={nomeDaCor(p.destaque_matiz)}>
              <Escolhas rotulo="Cor de destaque">
                {CORES.map((c) => (
                  <Escolha key={c.matiz} rotulo={c.nome} ativa={p.destaque_matiz === c.matiz} aoEscolher={() => mudar({ destaque_matiz: c.matiz })}>
                    <span className="amostra block size-9 rounded-full" style={{ "--amostra": c.matiz } as CSSProperties} />
                  </Escolha>
                ))}
              </Escolhas>
              <ReguaMatiz valor={p.destaque_matiz} aoMudar={(m) => mudar({ destaque_matiz: m })} />
            </Linha>
          </Grupo>

          <Grupo titulo="Texto">
            <Linha rotulo="Fonte">
              <Seletor rotulo="Fonte" opcoes={OPCOES_FONTE} valor={p.fonte} aoMudar={(fonte) => mudar({ fonte })} busca={false} />
            </Linha>
            <Linha rotulo="Tamanho">
              <div className="flex items-center gap-2">
                <Minus aria-hidden className="size-4 text-texto-fraco" />
                <Segmentos
                  rotulo="Tamanho do texto"
                  opcoes={TAMANHOS}
                  valor={p.tamanho_texto}
                  aoMudar={(tamanho_texto) => mudar({ tamanho_texto })}
                  className="flex-1"
                />
                <Plus aria-hidden className="size-4 text-texto-fraco" />
              </div>
            </Linha>
            <Linha rotulo="Espaçamento">
              <Segmentos rotulo="Espaçamento" opcoes={DENSIDADES} valor={p.densidade} aoMudar={(densidade) => mudar({ densidade })} className="w-full sm:w-auto" />
            </Linha>
          </Grupo>

          <Grupo titulo="Efeitos">
            <Interruptor
              rotulo="Menu lateral recolhido"
              ajuda="Só os ícones, no computador."
              ligado={p.menu_recolhido}
              aoMudar={(menu_recolhido) => mudar({ menu_recolhido })}
            />
            <Interruptor
              rotulo="Reduzir transparência"
              ajuda="Fundos sólidos, sem desfoque."
              ligado={p.transparencia === "reduzida"}
              aoMudar={(r) => mudar({ transparencia: r ? "reduzida" : "completa" })}
            />
            <Linha rotulo="Animações">
              <Segmentos rotulo="Animações" opcoes={MOVIMENTOS} valor={p.movimento} aoMudar={(movimento) => mudar({ movimento })} className="w-full sm:w-auto" />
            </Linha>
          </Grupo>
        </div>

        <aside aria-label="Prévia" className="flex flex-col gap-2 lg:sticky lg:top-0 lg:col-span-2">
          <h3 className="px-1 text-sm font-semibold text-texto-suave">Prévia</h3>
          <Previa
            nome={eu?.nome ?? ""}
            login={eu?.login ?? ""}
            papel={eu ? ROTULO_PAPEL[eu.papel] : ""}
            avatarMatiz={p.avatar_matiz} avatarSimbolo={p.avatar_simbolo} />
        </aside>
      </div>
    </div>
  );
}

function Grupo({ titulo, children }: { titulo: string; children: ReactNode }) {
  const id = useId();
  return (
    <section aria-labelledby={id} className="flex flex-col gap-2">
      <h3 id={id} className="px-1 text-sm font-semibold text-texto-suave">
        {titulo}
      </h3>
      <div className="flex flex-col gap-5 rounded-3xl bg-superficie p-5 shadow-suave">{children}</div>
    </section>
  );
}

function Linha({ rotulo, valor, children }: { rotulo: string; valor?: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-2.5">
      <div className="flex items-baseline justify-between gap-3">
        <span className="font-medium">{rotulo}</span>
        {valor && <span className="text-sm text-texto-suave">{valor}</span>}
      </div>
      {children}
    </div>
  );
}

function Escolhas({ rotulo, children }: { rotulo: string; children: ReactNode }) {
  return (
    <div role="group" aria-label={rotulo} className="flex flex-wrap gap-2">
      {children}
    </div>
  );
}

/** Botão redondo de escolha (cor ou símbolo), com anel e marca quando ativo. */
function Escolha({
  rotulo,
  ativa,
  aoEscolher,
  children,
}: {
  rotulo: string;
  ativa: boolean;
  aoEscolher: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      aria-label={rotulo}
      aria-pressed={ativa}
      onClick={aoEscolher}
      className={cn(
        "relative rounded-full p-0.5 ring-2 transition-all duration-200 ease-mola active:scale-90",
        ativa ? "ring-texto" : "ring-transparent hover:ring-texto/20",
      )}
    >
      {children}
      {ativa && (
        <span aria-hidden className="absolute -right-0.5 -bottom-0.5 grid size-4 place-items-center rounded-full bg-texto text-fundo">
          <Check className="size-3" strokeWidth={3} />
        </span>
      )}
    </button>
  );
}

function ReguaMatiz({ valor, aoMudar }: { valor: number; aoMudar: (m: number) => void }) {
  return (
    <input
      type="range"
      min={0}
      max={359}
      step={1}
      value={valor}
      onChange={(e) => aoMudar(Number(e.target.value))}
      aria-label="Matiz do destaque"
      aria-valuetext={`${valor} graus`}
      className="regua-matiz w-full"
    />
  );
}

/** Amostra viva da interface com as escolhas atuais (dados de exemplo). */
function Previa({
  nome,
  login,
  papel,
  avatarMatiz,
  avatarSimbolo,
}: {
  nome: string;
  login: string;
  papel: string;
  avatarMatiz: number | null;
  avatarSimbolo: string | null;
}) {
  return (
    <div aria-hidden className="pointer-events-none flex flex-col gap-4 rounded-3xl bg-superficie p-5 shadow-suave select-none">
      <div className="flex items-center gap-3">
        <Avatar nome={nome} login={login} matiz={avatarMatiz} simbolo={avatarSimbolo} />
        <div className="flex flex-col">
          <span className="font-semibold">{nome}</span>
          <span className="text-sm text-texto-suave">{papel}</span>
        </div>
      </div>
      <p className="text-2xl font-bold tracking-tight">Fechamento do mês</p>
      <div className="flex flex-col gap-0.5 rounded-2xl bg-texto/4 p-1">
        {["Ponto conferido", "Documentos do mês"].map((t, i) => (
          <ItemLista
            key={t}
            inicio={
              <span className="grid size-9 place-items-center rounded-full bg-primaria-fundo text-primaria">
                <FileText className="size-4" />
              </span>
            }
            titulo={t}
            detalhe={i === 0 ? "12 de 30 pessoas · 40%" : "Nada pendente"}
          />
        ))}
      </div>
      <p className="text-texto-suave">
        Números alinhados: <span className="tabular-nums text-texto">1.234,50 · 987,00</span>
      </p>
      <div className="flex flex-wrap gap-2">
        <span className="inline-flex h-10 items-center rounded-xl bg-primaria px-4 font-semibold text-sobre-primaria">Concluir</span>
        <span className="inline-flex h-10 items-center rounded-xl bg-texto/8 px-4 font-semibold">Depois</span>
      </div>
      <div className="h-2 overflow-hidden rounded-full bg-texto/8">
        <div className="h-full w-2/5 rounded-full bg-primaria" />
      </div>
    </div>
  );
}
