// Edição direta do vínculo (D53): tipo, admissão, encerramento (ou saída sem data + última informação), motivo opcional
// e, ao deixar de ser externo, a matrícula. Um PATCH grava o bloco; se apagaria linhas das séries, o servidor pede
// confirmação (prévia com a lista); se coincide com outro vínculo, oferece encurtar o outro. Excluir só sem uso.
import { useQueryClient } from "@tanstack/react-query";
import { Pencil, Trash2 } from "lucide-react";
import { useState } from "react";
import type { PerfilCompleto } from "@/api/ficha";
import { chavesPessoas, ROTULO_VINCULO, type TipoVinculo } from "@/api/pessoas";
import { ajusteDe, datasDoVinculo, type DatasEditadas, editarVinculo, excluirVinculo, type LinhaAApagar, linhasAApagar, ofertaDe, outroVinculo } from "@/api/vinculos";
import { textoPeriodo } from "@/componentes/pessoas/vinculo";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Segmentos } from "@/componentes/ui/segmentos";
import { Seletor } from "@/componentes/ui/seletor";
import { formatarData, hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";

type Vinculo = PerfilCompleto["vinculos"][number];
type Situacao = "aberto" | "encerrado" | "desconhecido";

const TIPOS: TipoVinculo[] = ["clt", "informal", "contrato", "externo_extra"];
const situacaoDe = (v: Vinculo): Situacao => (v.encerramento_desconhecido ? "desconhecido" : v.encerramento ? "encerrado" : "aberto");

export function EditarVinculo({ p, v, rotulo }: { p: PerfilCompleto; v: Vinculo; rotulo: string }) {
  const [aberto, setAberto] = useState(false);
  return (
    <>
      <Botao variante="secundaria" tamanho="pequeno" onClick={() => setAberto(true)} aria-label={`Editar o ${rotulo}`}>
        <Pencil aria-hidden className="size-4" />
        Editar vínculo
      </Botao>
      <Dialogo aberto={aberto} aoFechar={() => setAberto(false)} titulo={`Editar o ${rotulo}`} descricao="Corrige o vínculo no lugar; as linhas de cargo, escala e as outras acompanham as datas." className="md:w-2xl">
        {aberto && <Formulario p={p} v={v} aoFechar={() => setAberto(false)} />}
      </Dialogo>
    </>
  );
}

function Formulario({ p, v, aoFechar }: { p: PerfilCompleto; v: Vinculo; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [tipo, setTipo] = useState<TipoVinculo>(v.tipo);
  const [inicio, setInicio] = useState(v.inicio ?? "");
  const [situacao, setSituacao] = useState<Situacao>(situacaoDe(v));
  const [encerramento, setEncerramento] = useState(v.encerramento ?? "");
  const [ultima, setUltima] = useState(v.ultima_informacao ?? "");
  const [motivoSaida, setMotivoSaida] = useState(v.motivo_encerramento ?? "");
  const [matricula, setMatricula] = useState("");
  const [motivo, setMotivo] = useState("");
  const [erro, setErro] = useState<unknown>(null);
  const [apagar, setApagar] = useState<LinhaAApagar[] | null>(null);
  const [salvando, setSalvando] = useState(false);
  const [excluindo, setExcluindo] = useState(false);
  const [confirmaExcluir, setConfirmaExcluir] = useState(false);
  const oferta = ofertaDe(erro);
  const deixaDeSerExterno = v.tipo === "externo_extra" && tipo !== "externo_extra";

  const datas = (): DatasEditadas => ({
    inicio: inicio || null,
    encerramento: situacao === "encerrado" ? encerramento || null : null,
    encerramento_desconhecido: situacao === "desconhecido",
    ultima_informacao: situacao === "desconhecido" ? ultima || null : null,
    motivo_encerramento: situacao === "aberto" ? null : motivoSaida.trim() || null,
  });

  async function salvar(confirmar = false) {
    if (situacao === "encerrado" && !encerramento) return setErro(new Error("Informe o último dia do vínculo."));
    if (inicio && situacao === "encerrado" && encerramento < inicio) return setErro(new Error("O encerramento não pode ser antes da admissão."));
    const m = matricula.trim() === "" ? null : Number(matricula);
    if (deixaDeSerExterno && m != null && !Number.isInteger(m)) return setErro(new Error("Matrícula inválida."));
    setSalvando(true);
    setErro(null);
    try {
      const perfil = await editarVinculo(v.id, {
        versao: v.versao,
        ...(tipo !== v.tipo ? { tipo } : {}),
        datas: datas(),
        ...(deixaDeSerExterno && m != null ? { matricula: m } : {}),
        motivo: motivo.trim() || null,
        ...(confirmar ? { confirmar: true } : {}),
      });
      qc.setQueryData(chavesPessoas.perfil(p.id), perfil);
      void qc.invalidateQueries({ queryKey: ["pessoas", "lista"] });
      avisar("Vínculo salvo.");
      aoFechar();
    } catch (e) {
      const o = ofertaDe(e);
      if (o?.codigo === "confirmar_apagar") setApagar(linhasAApagar(o));
      else {
        if (o?.status === 409) void qc.invalidateQueries({ queryKey: chavesPessoas.perfil(p.id) });
        setErro(e);
      }
    } finally {
      setSalvando(false);
    }
  }

  // "Encurtar o outro vínculo até dd/mm": grava no outro e tenta de novo.
  const outro = oferta && (oferta.codigo === "vinculos_sobrepostos" || oferta.codigo === "vinculo_aberto") ? outroVinculo(oferta) : null;
  const ate = oferta ? ajusteDe(oferta).encurtar_vinculo_ate : null;
  async function encurtarOutro() {
    if (!outro || !ate) return;
    const atual = p.vinculos.find((x) => x.id === outro.id);
    setSalvando(true);
    try {
      const perfil = await editarVinculo(outro.id, { versao: atual?.versao ?? 0, datas: { ...(atual ? datasDoVinculo(atual) : outro.datas), encerramento: ate, encerramento_desconhecido: false, ultima_informacao: null } });
      qc.setQueryData(chavesPessoas.perfil(p.id), perfil);
      setSalvando(false);
      await salvar(apagar != null);
    } catch (e) {
      setSalvando(false);
      setErro(e);
    }
  }

  async function excluir() {
    setExcluindo(true);
    setErro(null);
    try {
      const perfil = await excluirVinculo(v.id);
      qc.setQueryData(chavesPessoas.perfil(p.id), perfil);
      void qc.invalidateQueries({ queryKey: ["pessoas", "lista"] });
      avisar("Vínculo excluído.");
      aoFechar();
    } catch (e) {
      setConfirmaExcluir(false);
      setErro(e);
    } finally {
      setExcluindo(false);
    }
  }

  if (apagar) {
    return (
      <div className="flex flex-col gap-4 p-6 pt-3">
        <Aviso tom="aviso" titulo="Estas linhas serão apagadas">
          <span>Ficam fora do vínculo com as novas datas. Confirme para salvar mesmo assim.</span>
        </Aviso>
        <ul aria-label="Linhas que serão apagadas" className="flex flex-col gap-1.5">
          {apagar.map((l) => (
            <li key={l.id} className="rounded-xl bg-texto/5 px-3 py-2 text-sm">
              {l.texto}
            </li>
          ))}
        </ul>
        {erro != null && <Aviso tom="perigo">{oferta ? oferta.mensagem : mensagemDeErro(erro)}</Aviso>}
        {outro && ate && (
          <Botao variante="secundaria" onClick={() => void encurtarOutro()} disabled={salvando}>
            Encurtar o outro vínculo até {formatarData(ate)}
          </Botao>
        )}
        <div className="flex justify-end gap-2">
          <Botao variante="fantasma" onClick={() => setApagar(null)}>
            Voltar
          </Botao>
          <Botao variante="perigo" carregando={salvando} onClick={() => void salvar(true)}>
            Confirmar
          </Botao>
        </div>
      </div>
    );
  }

  return (
    <form
      noValidate
      className="flex flex-col gap-4 p-6 pt-3"
      onSubmit={(e) => {
        e.preventDefault();
        void salvar();
      }}
    >
      <div className="grid gap-4 sm:grid-cols-2">
        <Seletor rotulo="Tipo" opcoes={TIPOS.map((t) => ({ valor: t, rotulo: ROTULO_VINCULO[t] }))} valor={tipo} aoMudar={setTipo} />
        <CampoData rotulo="Admissão" valor={inicio || null} aoMudar={setInicio} />
      </div>
      <Segmentos
        rotulo="Situação"
        opcoes={[
          { valor: "aberto", rotulo: "Em aberto" },
          { valor: "encerrado", rotulo: "Encerrado em" },
          { valor: "desconhecido", rotulo: "Saída sem data" },
        ]}
        valor={situacao}
        aoMudar={setSituacao}
        className="w-full"
      />
      {situacao === "encerrado" && <CampoData rotulo="Último dia do vínculo" valor={encerramento || null} aoMudar={setEncerramento} atalhos={[{ rotulo: "Hoje", data: hoje() }]} />}
      {situacao === "desconhecido" && <CampoData rotulo="Última informação (opcional)" valor={ultima || null} aoMudar={setUltima} />}
      {situacao !== "aberto" && <Campo rotulo="Motivo da saída (opcional)" value={motivoSaida} autoComplete="off" onChange={(e) => setMotivoSaida(e.target.value)} />}
      {deixaDeSerExterno && <Campo rotulo="Matrícula (vazio: a próxima livre)" inputMode="numeric" autoComplete="off" value={matricula} onChange={(e) => setMatricula(e.target.value)} />}
      {tipo === "externo_extra" && v.tipo !== "externo_extra" && <Aviso tom="aviso">Externo não tem cargo, escala nem benefícios: as linhas deles serão apagadas, com confirmação.</Aviso>}
      <Campo rotulo="Motivo da correção (opcional)" value={motivo} autoComplete="off" onChange={(e) => setMotivo(e.target.value)} />
      {erro != null && (
        <Aviso tom="perigo">
          {oferta ? oferta.mensagem : mensagemDeErro(erro)}
          {oferta?.codigo === "vinculo_em_uso" && Array.isArray(oferta.dados.usos) && (
            <ul aria-label="O que usa o vínculo" className="list-disc pl-5">
              {(oferta.dados.usos as Array<{ nome: string; quantidade: number }>).map((u) => (
                <li key={u.nome}>
                  {u.nome}: {u.quantidade}
                </li>
              ))}
            </ul>
          )}
          {outro && ate && (
            <span className="mt-1 flex">
              <Botao variante="secundaria" tamanho="pequeno" onClick={() => void encurtarOutro()} disabled={salvando}>
                Encurtar o outro vínculo até {formatarData(ate)}
              </Botao>
            </span>
          )}
        </Aviso>
      )}
      <p className="text-sm text-texto-fraco">Hoje: {textoPeriodo(v.inicio, v.encerramento)}</p>
      <div className="flex flex-wrap items-center justify-between gap-2">
        {confirmaExcluir ? (
          <span className="flex items-center gap-2">
            <Botao variante="fantasma" tamanho="pequeno" onClick={() => setConfirmaExcluir(false)}>
              Voltar
            </Botao>
            <Botao variante="perigo" tamanho="pequeno" carregando={excluindo} onClick={() => void excluir()}>
              Confirmar exclusão do vínculo
            </Botao>
          </span>
        ) : (
          <Botao variante="fantasma" tamanho="pequeno" className="text-perigo" onClick={() => setConfirmaExcluir(true)}>
            <Trash2 aria-hidden className="size-4" />
            Excluir vínculo
          </Botao>
        )}
        <span className="flex gap-2">
          <Botao variante="fantasma" onClick={aoFechar}>
            Cancelar
          </Botao>
          <Botao type="submit" carregando={salvando}>
            Salvar
          </Botao>
        </span>
      </div>
    </form>
  );
}
