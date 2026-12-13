// Ficha › Benefícios (F3, fatia 1): o que o vínculo recebe (VA, VT com passagens por dia, adiantamento), com vigência.
// Mudança abre uma linha nova a partir da data; correção troca no lugar. O valor em reais vem de Configurações › Valores.
// A série vem no perfil (`vinculo.elegibilidade`, `versoes.elegibilidade`); a gravação devolve o perfil inteiro.
import { useQueryClient } from "@tanstack/react-query";
import { Pencil } from "lucide-react";
import { useRef, useState } from "react";
import { eErroApi } from "@/api/cliente";
import type { VinculoCompleto } from "@/api/ficha";
import { alterarElegibilidade, type Elegibilidade } from "@/api/pagamentos";
import { chavesPessoas } from "@/api/pessoas";
import { Linha } from "@/componentes/pessoas/edicao";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Balao } from "@/componentes/ui/balao";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Interruptor } from "@/componentes/ui/interruptor";
import { Segmentos } from "@/componentes/ui/segmentos";
import { formatarData, formatarDataCurta, hoje, primeiroDoMes, primeiroDoProximoMes } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { Trilha } from "@/telas/Cadastros";
import { Bloco } from "./comum";

const PASSAGENS_PADRAO = 2;

/** "VA · VT (2 por dia) · Adiantamento"; "Nenhum" sem nada. */
export function resumoAtribuicao(l: Elegibilidade | null | undefined): string {
  if (!l) return "Nenhum";
  const partes = [l.va && "VA", l.vt && `VT (${l.vt_passagens_dia ?? PASSAGENS_PADRAO} por dia)`, l.adiantamento && "Adiantamento"].filter(Boolean);
  return partes.length ? partes.join(" · ") : "Nenhum";
}

export function BeneficiosDoVinculo({ pessoaId, v, podeEditar }: { pessoaId: string; v: VinculoCompleto; podeEditar: boolean }) {
  const [aberto, setAberto] = useState(false);
  const ancora = useRef<HTMLButtonElement>(null);
  const hj = hoje();
  const linhas = [...v.elegibilidade].sort((a, b) => a.inicio.localeCompare(b.inicio));
  const linhaAtual = linhas.find((l) => l.inicio <= hj && (l.fim == null || hj < l.fim)) ?? null;
  const atual = linhaAtual?.valor ?? null;
  const futuras = linhas.filter((l) => l.inicio > hj);
  return (
    <Bloco
      titulo="Recebe"
      acao={
        podeEditar && (
          <button
            ref={ancora}
            type="button"
            aria-haspopup="dialog"
            aria-expanded={aberto}
            aria-label="Mudar benefícios"
            onClick={() => setAberto((x) => !x)}
            className="flex h-7 items-center gap-1.5 rounded-full bg-texto/6 px-2.5 text-xs font-semibold text-texto-suave transition-colors hover:bg-texto/10 hover:text-texto"
          >
            <Pencil aria-hidden className="size-3" />
            Mudar
          </button>
        )
      }
    >
      <>
          <Linha rotulo="VA">{sim(atual?.va)}</Linha>
          <Linha rotulo="VT">{atual?.vt ? `Sim · ${atual.vt_passagens_dia ?? PASSAGENS_PADRAO} passagens por dia` : "Não"}</Linha>
          <Linha rotulo="Adiantamento">{sim(atual?.adiantamento)}</Linha>
          {(linhaAtual || futuras.length > 0) && (
            <p className="pt-1 text-sm text-texto-fraco tabular-nums">
              {[linhaAtual && `desde ${formatarDataCurta(linhaAtual.inicio)}`, ...(linhas.length > 1 ? [] : futuras.map((f) => `${resumoAtribuicao(f.valor)} a partir de ${formatarDataCurta(f.inicio)}`))]
                .filter(Boolean)
                .join(" · ")}
            </p>
          )}
          {linhas.length > 1 && (
            <div className="pt-3">
              <Trilha itens={linhas.map((l) => ({ id: l.id, inicio: l.inicio, fim: l.fim, texto: resumoAtribuicao(l.valor) }))} />
            </div>
          )}
          <Balao ancora={ancora} aberto={aberto} aoFechar={() => setAberto(false)} rotulo="Mudar benefícios" lado="abaixo-fim">
            <PainelAtribuicao pessoaId={pessoaId} vinculoId={v.id} atual={atual} versao={v.versoes.elegibilidade} aoFechar={() => setAberto(false)} />
          </Balao>
      </>
    </Bloco>
  );
}

const sim = (v: boolean | undefined) => (v ? "Sim" : "Não");

function PainelAtribuicao({
  pessoaId,
  vinculoId,
  atual: base,
  versao,
  aoFechar,
}: {
  pessoaId: string;
  vinculoId: string;
  atual: Elegibilidade | null;
  versao: string;
  aoFechar: () => void;
}) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const hj = hoje();
  const [va, setVa] = useState(base?.va ?? false);
  const [vt, setVt] = useState(base?.vt ?? false);
  const [passagens, setPassagens] = useState(String(base?.vt_passagens_dia ?? PASSAGENS_PADRAO));
  const [adiantamento, setAdiantamento] = useState(base?.adiantamento ?? false);
  const [data, setData] = useState(primeiroDoProximoMes(hj));
  const [tipo, setTipo] = useState<"mudanca" | "correcao">("mudanca");
  const [motivo, setMotivo] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);
  const nPassagens = /^\d{1,2}$/.test(passagens.trim()) ? Number(passagens) : null;
  const novo: Elegibilidade = { va, vt, vt_passagens_dia: vt ? nPassagens : null, adiantamento };
  const igual = resumoAtribuicao(novo) === resumoAtribuicao(base);

  async function salvar() {
    if (vt && !nPassagens) return setErro("Informe as passagens por dia.");
    if (igual) return setErro("Nada mudou.");
    setSalvando(true);
    setErro(null);
    try {
      const perfil = await alterarElegibilidade(vinculoId, { valor: novo, a_partir_de: data, tipo, motivo: motivo.trim() || null, versao });
      qc.setQueryData(chavesPessoas.perfil(pessoaId), perfil);
      aoFechar();
      avisar(tipo === "correcao" ? "Benefícios corrigidos." : data > hj ? `Mudança agendada para ${formatarData(data)}.` : `Benefícios alterados a partir de ${formatarData(data)}.`);
    } catch (x) {
      if (eErroApi(x, 409)) void qc.invalidateQueries({ queryKey: chavesPessoas.perfil(pessoaId) });
      setErro(mensagemDeErro(x));
    } finally {
      setSalvando(false);
    }
  }

  return (
    <form
      noValidate
      onSubmit={(e) => {
        e.preventDefault();
        void salvar();
      }}
      className="flex w-96 max-w-full flex-col gap-3 max-md:w-full"
    >
      <p className="font-semibold">
        <span className="text-texto-suave">{resumoAtribuicao(base)}</span> → <span className="text-primaria">{resumoAtribuicao(novo)}</span>
      </p>
      <div className="flex flex-col divide-y divide-texto/6 rounded-xl bg-texto/4 px-3">
        <Chave rotulo="VA" ligado={va} aoMudar={setVa} />
        <Chave rotulo="VT" ligado={vt} aoMudar={setVt} />
        {vt && (
          <div className="py-2">
            <Campo rotulo="Passagens por dia" inputMode="numeric" autoComplete="off" value={passagens} onChange={(e) => setPassagens(e.target.value)} className="w-24" />
          </div>
        )}
        <Chave rotulo="Adiantamento" ligado={adiantamento} aoMudar={setAdiantamento} />
      </div>
      <CampoData
        rotulo="A partir de"
        valor={data}
        aoMudar={(d) => d && setData(d)}
        atalhos={[
          { rotulo: "Hoje", data: hj },
          { rotulo: "1º do mês", data: primeiroDoMes(hj) },
          { rotulo: "1º do próximo mês", data: primeiroDoProximoMes(hj) },
        ]}
      />
      <Segmentos
        rotulo="Tipo de alteração"
        opcoes={[
          { valor: "mudanca", rotulo: "É uma mudança" },
          { valor: "correcao", rotulo: "É uma correção" },
        ]}
        valor={tipo}
        aoMudar={setTipo}
        className="w-full"
      />
      <Campo rotulo="Motivo (opcional)" value={motivo} autoComplete="off" onChange={(e) => setMotivo(e.target.value)} />
      {erro && <Aviso tom="perigo">{erro}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao type="submit" carregando={salvando}>
          Salvar
        </Botao>
      </div>
    </form>
  );
}

function Chave({ rotulo, ligado, aoMudar }: { rotulo: string; ligado: boolean; aoMudar: (v: boolean) => void }) {
  return (
    <div className="flex items-center justify-between gap-3 py-2">
      <span className="font-medium">{rotulo}</span>
      <Interruptor rotulo={rotulo} ligado={ligado} aoMudar={aoMudar} />
    </div>
  );
}
