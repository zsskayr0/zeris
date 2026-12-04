import type { CSSProperties } from "react";
import { MarcaAnimada } from "@/componentes/marca/Marca";

/** Curvas de luz do painel, cada uma numa cor da paleta do ZERIS (classes `arte-curva-N`). */
const CURVAS = [
  { d: "M -60 990 C 170 830, 300 650, 470 520 S 700 300, 880 240", classe: "arte-curva-1", duracao: "9s", atraso: "0s" },
  { d: "M 40 1010 C 250 870, 380 700, 545 600 S 770 420, 900 390", classe: "arte-curva-2", duracao: "11s", atraso: "-4s" },
  { d: "M -140 900 C 50 760, 240 730, 380 560 S 620 210, 840 110", classe: "arte-curva-3", duracao: "13s", atraso: "-8s" },
];

/** Cada camada é um trecho da curva com a mesma frente: juntas formam um cometa que esmaece na cauda. */
const CAMADAS = [
  { comprimento: 0.4, opacidade: 0.12, largura: 2 },
  { comprimento: 0.24, opacidade: 0.24, largura: 2 },
  { comprimento: 0.12, opacidade: 0.45, largura: 2.2 },
  { comprimento: 0.04, opacidade: 0.95, largura: 2.6 },
];
const COMPRIMENTO_MAX = 0.4;

/**
 * Painel decorativo da entrada (D25): brilhos que derivam, curvas de luz e a marca animada.
 * Só em telas largas; sempre escuro (é arte, não acompanha o tema). Nenhuma figura de animal: só luz abstrata.
 */
export function ArteEntrada({ instituicao }: { instituicao?: string | null | undefined }) {
  return (
    <div aria-hidden className="arte-entrada relative hidden overflow-hidden lg:block lg:flex-1">
      <div className="arte-brilho arte-brilho-a" />
      <div className="arte-brilho arte-brilho-b" />

      <svg viewBox="0 0 800 900" preserveAspectRatio="xMidYMid slice" className="absolute inset-0 h-full w-full">
        <defs>
          <filter id="arte-brilho" filterUnits="userSpaceOnUse" x="-200" y="-200" width="1200" height="1400">
            <feGaussianBlur stdDeviation="5" result="desfoque" />
            <feMerge>
              <feMergeNode in="desfoque" />
              <feMergeNode in="SourceGraphic" />
            </feMerge>
          </filter>
        </defs>
        {CURVAS.map((curva) => (
          <g key={curva.d} className={curva.classe}>
            <path d={curva.d} pathLength={1} className="arte-linha-base" />
            <g filter="url(#arte-brilho)">
              {CAMADAS.map((camada) => (
                <path
                  key={camada.comprimento}
                  d={curva.d}
                  pathLength={1}
                  className="arte-linha-luz"
                  style={
                    {
                      strokeDasharray: `${camada.comprimento} 3`,
                      strokeOpacity: camada.opacidade,
                      strokeWidth: camada.largura,
                      "--de": camada.comprimento,
                      "--ate": camada.comprimento - (1 + COMPRIMENTO_MAX),
                      animationDuration: curva.duracao,
                      animationDelay: curva.atraso,
                    } as CSSProperties
                  }
                />
              ))}
            </g>
          </g>
        ))}
      </svg>

      <div className="arte-vinheta" />
      <div className="absolute top-12 left-12 flex items-center gap-4">
        <MarcaAnimada tamanho={64} />
        <span className="arte-texto font-display text-3xl tracking-wide">ZERIS</span>
      </div>

      <div className="absolute bottom-12 left-12 flex max-w-md flex-col gap-2">
        {instituicao && <p className="arte-texto-suave text-lg">{instituicao}</p>}
        <p className="arte-texto font-display text-2xl leading-snug">Pessoas, documentos e o fechamento do mês num lugar só.</p>
      </div>
    </div>
  );
}
