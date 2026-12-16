import { useQuery } from "@tanstack/react-query";
import { ALargeSmall, Check, CircleUserRound, Droplet, Layers, PanelLeft, PanelRight, RotateCcw, Rows3, Shapes, Sparkles, Type, Wind } from "lucide-react";
import type { CSSProperties, ReactNode } from "react";
import { consultaEu } from "@/api/consultas";
import { Avatar } from "@/componentes/Avatar";
import { Cabecalho, Linha, Secao } from "@/componentes/config/pecas";
import { SIMBOLOS } from "@/componentes/simbolos";
import { Botao } from "@/componentes/ui/botao";
import { Interruptor } from "@/componentes/ui/interruptor";
import { Segmentos } from "@/componentes/ui/segmentos";
import { Seletor } from "@/componentes/ui/seletor";
import { type Densidade, FONTES, matizDoLogin, type Movimento, PADRAO, type TamanhoTexto } from "@/lib/preferencias";
import { usePreferencias } from "@/lib/usePreferencias";
import { cn } from "@/lib/utils";
import { SeletorTema } from "@/telas/SeletorTema";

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

/** Configurações › Aparência: tudo vale na hora, no ZERIS inteiro (inclusive nesta janela). */
export function TelaAparencia() {
  const { preferencias: p, mudar } = usePreferencias();
  const { data: eu } = useQuery(consultaEu);

  return (
    <div className="flex flex-col gap-6">
      <Cabecalho titulo="Aparência">
        <Botao variante="fantasma" tamanho="pequeno" onClick={() => mudar(PADRAO)}>
          <RotateCcw aria-hidden className="size-3.5" />
          Restaurar padrão
        </Botao>
      </Cabecalho>

      <SeletorTema tema={p.tema} aoEscolher={(tema) => mudar({ tema })} />

      <Secao titulo="Cor">
        <Linha Icone={Droplet} titulo="Cor de destaque" descricao={nomeDaCor(p.destaque_matiz)}>
          <Escolhas rotulo="Cor de destaque">
            {CORES.map((c) => (
              <Escolha key={c.matiz} rotulo={c.nome} ativa={p.destaque_matiz === c.matiz} aoEscolher={() => mudar({ destaque_matiz: c.matiz })}>
                <span className="amostra block size-6 rounded-full" style={{ "--amostra": c.matiz } as CSSProperties} />
              </Escolha>
            ))}
          </Escolhas>
        </Linha>
        <div className="px-4 py-3">
          <ReguaMatiz valor={p.destaque_matiz} aoMudar={(m) => mudar({ destaque_matiz: m })} />
        </div>
      </Secao>

      <Secao titulo="Texto e tamanho">
        <Linha Icone={Type} titulo="Fonte">
          <Seletor rotulo="Fonte" opcoes={OPCOES_FONTE} valor={p.fonte} aoMudar={(fonte) => mudar({ fonte })} busca={false} className="h-9 w-52 border border-borda" />
        </Linha>
        <Linha Icone={ALargeSmall} titulo="Tamanho do texto">
          <Segmentos rotulo="Tamanho do texto" opcoes={TAMANHOS} valor={p.tamanho_texto} aoMudar={(tamanho_texto) => mudar({ tamanho_texto })} />
        </Linha>
        <Linha Icone={Rows3} titulo="Densidade">
          <Segmentos rotulo="Densidade" opcoes={DENSIDADES} valor={p.densidade} aoMudar={(densidade) => mudar({ densidade })} />
        </Linha>
      </Secao>

      <Secao titulo="Movimento e transparência">
        <Linha Icone={Wind} titulo="Animações">
          <Segmentos rotulo="Animações" opcoes={MOVIMENTOS} valor={p.movimento} aoMudar={(movimento) => mudar({ movimento })} />
        </Linha>
        <Linha Icone={Layers} titulo="Reduzir transparência" descricao="Fundos sólidos, sem desfoque.">
          <Interruptor rotulo="Reduzir transparência" ligado={p.transparencia === "reduzida"} aoMudar={(r) => mudar({ transparencia: r ? "reduzida" : "completa" })} />
        </Linha>
        <Linha Icone={PanelLeft} titulo="Menu lateral recolhido" descricao="Só os ícones, no computador.">
          <Interruptor rotulo="Menu lateral recolhido" ligado={p.menu_recolhido} aoMudar={(menu_recolhido) => mudar({ menu_recolhido })} />
        </Linha>
        <Linha Icone={PanelRight} titulo="Painel ao clicar num arquivo" descricao="Em Documentos, um clique abre o painel lateral.">
          <Interruptor rotulo="Painel ao clicar num arquivo" ligado={p.documentos_painel} aoMudar={(documentos_painel) => mudar({ documentos_painel })} />
        </Linha>
      </Secao>

      <Secao titulo="Avatar">
        <Linha Icone={CircleUserRound} titulo="Cor do avatar">
          {eu && <Avatar nome={eu.nome} login={eu.login} matiz={p.avatar_matiz} simbolo={p.avatar_simbolo} className="mr-1" />}
          <Escolhas rotulo="Cor do avatar">
            <Escolha rotulo="Automática" ativa={p.avatar_matiz === null} aoEscolher={() => mudar({ avatar_matiz: null })}>
              {/* A cor que o ZERIS deriva do usuário, com um selo de "automático". */}
              <span className="avatar grid size-6 place-items-center rounded-full" style={{ "--avatar-matiz": matizDoLogin(eu?.login ?? "") } as CSSProperties}>
                <Sparkles aria-hidden className="size-3.5" />
              </span>
            </Escolha>
            {CORES.map((c) => (
              <Escolha key={c.matiz} rotulo={c.nome} ativa={p.avatar_matiz === c.matiz} aoEscolher={() => mudar({ avatar_matiz: c.matiz })}>
                <span className="avatar block size-6 rounded-full" style={{ "--avatar-matiz": c.matiz } as CSSProperties} />
              </Escolha>
            ))}
          </Escolhas>
        </Linha>
        <Linha Icone={Shapes} titulo="Símbolo do avatar">
          <Escolhas rotulo="Símbolo do avatar">
            <Escolha rotulo="Iniciais" ativa={p.avatar_simbolo === null} aoEscolher={() => mudar({ avatar_simbolo: null })}>
              <span className="grid size-7 place-items-center rounded-full bg-texto/8 text-xs font-semibold">Aa</span>
            </Escolha>
            {SIMBOLOS.map(({ id, nome, Icone }) => (
              <Escolha key={id} rotulo={nome} ativa={p.avatar_simbolo === id} aoEscolher={() => mudar({ avatar_simbolo: id })}>
                <span className="grid size-7 place-items-center rounded-full bg-texto/8">
                  <Icone aria-hidden className="size-4" />
                </span>
              </Escolha>
            ))}
          </Escolhas>
        </Linha>
      </Secao>
    </div>
  );
}

function Escolhas({ rotulo, children }: { rotulo: string; children: ReactNode }) {
  return (
    <div role="group" aria-label={rotulo} className="flex flex-wrap justify-end gap-1.5">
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
        <span aria-hidden className="absolute -right-1 -bottom-1 grid size-3.5 place-items-center rounded-full bg-texto text-fundo">
          <Check className="size-2.5" strokeWidth={3.5} />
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
