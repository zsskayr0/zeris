// Perdoar dia (D46), na própria ocorrência: falta, falta parcial ou atestado, com o alcance escolhido na hora.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import {
  type AlcanceAbono,
  conceder,
  type ConcessaoAplicada,
  consultaConcessoes,
  perdaoDe,
  relerAposConcessao,
  ROTULO_ALCANCE,
} from "@/api/concessoes";
import { consultaEu } from "@/api/consultas";
import type { LinhaGrade } from "@/api/ocorrencias";
import { DialogoRevogar } from "@/componentes/concessoes/Concessoes";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Balao } from "@/componentes/ui/balao";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Segmentos } from "@/componentes/ui/segmentos";
import { formatarData } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { ddmm } from "@/telas/ocorrencias/entrada";

const PERDOAVEIS = ["falta", "falta_parcial", "atestado"];

export function Perdao({ linha: l }: { linha: LinhaGrade }) {
  const { data: eu } = useQuery(consultaEu);
  const pode = eu?.capacidades.conceder_ajuste === true;
  const ancora = useRef<HTMLButtonElement>(null);
  const [aberto, setAberto] = useState(false);
  const [perdoando, setPerdoando] = useState(false);
  const [revogando, setRevogando] = useState<ConcessaoAplicada | null>(null);
  const nome = `${l.tipo_nome} de ${l.pessoa_nome ?? "—"} em ${ddmm(l.inicio)}`;
  // Quem lê: Direção e Administrativo (a Consulta recebe 403).
  const lista = useQuery({ ...consultaConcessoes, enabled: eu?.capacidades.editar_dados === true });
  const p = perdaoDe(lista.data, l.id);
  if (!p && !(pode && l.pessoa_id && PERDOAVEIS.includes(l.efeito))) return null;
  const rotulo = p ? `perdoado · ${ROTULO_ALCANCE[p.alcance ?? "beneficios"]}` : "Perdoar";
  return (
    <span className="mt-1 flex">
      {p ? (
        <button
          ref={ancora}
          type="button"
          aria-expanded={aberto}
          onClick={() => setAberto((a) => !a)}
          className="rounded-full bg-info/15 px-2 text-xs font-semibold text-info"
        >
          {rotulo}
        </button>
      ) : (
        <button
          type="button"
          aria-label={`Perdoar ${nome}`}
          onClick={() => setPerdoando(true)}
          className="rounded-md text-xs text-texto-suave underline-offset-2 hover:text-texto hover:underline"
        >
          Perdoar
        </button>
      )}
      {p && (
        <Balao ancora={ancora} aberto={aberto} aoFechar={() => setAberto(false)} rotulo={`Perdão: ${nome}`} lado="abaixo-fim" className="md:w-xs">
          <div className="flex flex-col items-start gap-1 text-left text-sm">
            <p>{p.motivo}</p>
            <p className="text-xs text-texto-suave">
              {p.por}, {formatarData(p.em.slice(0, 10))}
            </p>
            {pode && (
              <Botao
                tamanho="pequeno"
                variante="fantasma"
                onClick={() => {
                  setAberto(false);
                  setRevogando({ id: p.id, tipo: p.tipo, motivo: p.motivo, por: p.por, em: p.em, texto: `${nome}: ${rotulo}` });
                }}
              >
                Revogar
              </Botao>
            )}
          </div>
        </Balao>
      )}
      <Dialogo aberto={perdoando} aoFechar={() => setPerdoando(false)} titulo={`Perdoar ${nome}`} className="md:w-md">
        {perdoando && <FormPerdoar ocorrencia={l.id} aoFechar={() => setPerdoando(false)} />}
      </Dialogo>
      <DialogoRevogar alvo={revogando} aoFechar={() => setRevogando(null)} />
    </span>
  );
}

function FormPerdoar({ ocorrencia, aoFechar }: { ocorrencia: string; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [alcance, setAlcance] = useState<AlcanceAbono>("beneficios");
  const [motivo, setMotivo] = useState("");
  const [erro, setErro] = useState<{ motivo?: string; geral?: string }>({});
  const [enviando, setEnviando] = useState(false);
  const chave = useRef(crypto.randomUUID());
  async function enviar() {
    if (!motivo.trim()) return setErro({ motivo: "Informe o motivo." });
    setEnviando(true);
    try {
      await conceder({ tipo: "abono", ocorrencia_id: ocorrencia, alcance, motivo: motivo.trim() }, chave.current);
      relerAposConcessao(qc);
      avisar("Perdoado.");
      aoFechar();
    } catch (e) {
      setErro({ geral: mensagemDeErro(e) ?? "Não foi possível perdoar." });
      chave.current = crypto.randomUUID();
    } finally {
      setEnviando(false);
    }
  }
  return (
    <form
      noValidate
      // O diálogo está dentro da linha da grade: as teclas não podem chegar aos atalhos dela.
      onKeyDown={(e) => e.stopPropagation()}
      onDoubleClick={(e) => e.stopPropagation()}
      className="flex flex-col gap-4 text-left"
      onSubmit={(e) => {
        e.preventDefault();
        void enviar();
      }}
    >
      <Segmentos
        rotulo="Alcance"
        opcoes={(["beneficios", "folha", "ambos"] as const).map((valor) => ({ valor, rotulo: ROTULO_ALCANCE[valor] }))}
        valor={alcance}
        aoMudar={setAlcance}
        className="self-start"
      />
      <Campo rotulo="Motivo" autoComplete="off" data-autofocus value={motivo} onChange={(e) => setMotivo(e.target.value)} erro={erro.motivo} />
      {erro.geral && <Aviso tom="perigo">{erro.geral}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao type="submit" carregando={enviando}>
          Perdoar
        </Botao>
      </div>
    </form>
  );
}
