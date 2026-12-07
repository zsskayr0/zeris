import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { ArrowLeft, RotateCcw, Search, UserRoundCheck } from "lucide-react";
import { type ReactNode, useEffect, useId, useState } from "react";
import { eErroApi } from "@/api/cliente";
import {
  buscarReadmissao,
  type Candidato,
  chavesPessoas,
  consultaCargos,
  consultaEquipes,
  criarPessoa,
  readmitir,
  ROTULO_VINCULO,
  type TipoVinculo,
} from "@/api/pessoas";
import { EtiquetaVinculo } from "@/componentes/pessoas/etiquetas";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Interruptor } from "@/componentes/ui/interruptor";
import { Segmentos } from "@/componentes/ui/segmentos";
import { Seletor } from "@/componentes/ui/seletor";
import { cpfValido, mascararCpf, soDigitos } from "@/lib/cpf";
import { formatarData, hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";

const TIPOS: TipoVinculo[] = ["clt", "informal", "contrato", "externo_extra"];
const SEM_EQUIPE = "sem-equipe";

/** Espera a pessoa parar de digitar antes de buscar. */
function useAtrasado<T>(valor: T, ms = 250): T {
  const [v, setV] = useState(valor);
  useEffect(() => {
    const t = setTimeout(() => setV(valor), ms);
    return () => clearTimeout(t);
  }, [valor, ms]);
  return v;
}

type Vinculo = { tipo: TipoVinculo; especialidade: string; inicio: string; cargo: string; equipe: string };

/**
 * Novo cadastro e readmissão (ZERIS-FRONTEND §3.3). O nome (ou o CPF) busca enquanto se digita; se a pessoa já
 * passou pela casa: "Encontramos… [Readmitir] [É outra pessoa]". A readmissão abre um vínculo novo, pré-preenchido.
 */
export function NovaPessoa({ aberto, aoFechar }: { aberto: boolean; aoFechar: () => void }) {
  return (
    <Dialogo aberto={aberto} aoFechar={aoFechar} titulo="Nova pessoa" className="md:w-xl">
      <Formulario aoFechar={aoFechar} />
    </Dialogo>
  );
}

function Formulario({ aoFechar }: { aoFechar: () => void }) {
  const qc = useQueryClient();
  const navigate = useNavigate();
  const avisar = useAvisar();
  // Uma chave por abertura: repetir o envio (rede instável, clique duplo) não cria duas pessoas.
  const [chave] = useState(() => crypto.randomUUID());
  const [nome, setNome] = useState("");
  const [cpf, setCpf] = useState("");
  const [telefone, setTelefone] = useState("");
  const [vinculo, setVinculo] = useState<Vinculo>({ tipo: "clt", especialidade: "", inicio: hoje(), cargo: "", equipe: SEM_EQUIPE });
  const [descartados, setDescartados] = useState<string[]>([]);
  const [readmitindo, setReadmitindo] = useState<Candidato | null>(null);
  const [fimAnterior, setFimAnterior] = useState<string>(hoje());
  const [fimDesconhecido, setFimDesconhecido] = useState(false);
  const [erros, setErros] = useState<Partial<Record<"nome" | "cpf" | "cargo" | "especialidade" | "geral", string>>>({});
  const [salvando, setSalvando] = useState(false);

  const digitos = soDigitos(cpf);
  const termo = useAtrasado(digitos.length === 11 ? digitos : nome.trim());
  const busca = useQuery({
    queryKey: ["pessoas", "readmissao", termo],
    queryFn: () => buscarReadmissao(termo),
    enabled: termo.length >= 3 && !readmitindo,
    staleTime: 10_000,
  });
  const achados = (busca.data ?? []).filter((c) => !descartados.includes(c.id));

  function escolherReadmissao(c: Candidato) {
    setReadmitindo(c);
    setNome(c.nome);
    setVinculo((v) => ({
      ...v,
      tipo: c.ultimo_tipo ?? v.tipo,
      cargo: c.ultimo_cargo_id ?? v.cargo,
      equipe: c.ultima_equipe_id ?? SEM_EQUIPE,
    }));
  }

  function validar(): boolean {
    const e: typeof erros = {};
    if (!readmitindo && !nome.trim()) e.nome = "Informe o nome.";
    if (!readmitindo && digitos && !cpfValido(digitos)) e.cpf = "CPF inválido. Confira os dígitos.";
    if (vinculo.tipo !== "externo_extra" && !vinculo.cargo) e.cargo = "Escolha o cargo.";
    if (vinculo.tipo === "contrato" && !vinculo.especialidade.trim()) e.especialidade = "Informe a especialidade.";
    setErros(e);
    return Object.keys(e).length === 0;
  }

  async function enviar() {
    if (!validar()) return;
    setSalvando(true);
    const externo = vinculo.tipo === "externo_extra";
    const equipe = !externo && vinculo.equipe !== SEM_EQUIPE ? vinculo.equipe : null;
    const novo = {
      tipo: vinculo.tipo,
      inicio: externo ? null : vinculo.inicio,
      cargo_id: vinculo.cargo || null,
      equipe_id: equipe,
      tipo_escala: externo ? null : equipe ? ("plantao_12x36" as const) : ("expediente_5x2" as const),
      especialidade: vinculo.tipo === "contrato" ? vinculo.especialidade.trim() : null,
    };
    try {
      const { id } = readmitindo
        ? await readmitir(
            readmitindo.id,
            readmitindo.situacao === "desconhecida" ? { ...novo, encerramento_anterior: fimDesconhecido ? null : fimAnterior } : novo,
            chave,
          )
        : await criarPessoa({ ...novo, nome: nome.trim(), cpf: digitos || null, telefone: telefone.trim() || null }, chave);
      void qc.invalidateQueries({ queryKey: chavesPessoas.todas });
      // Primeiro sai do diálogo: o aviso nasce na camada de baixo, e não dentro da janela que está fechando.
      await navigate({ to: "/pessoas/$id", params: { id } });
      avisar(readmitindo ? "Readmissão registrada." : "Pessoa cadastrada.");
    } catch (e) {
      if (eErroApi(e, 409, "cpf_duplicado")) setErros({ cpf: mensagemDeErro(e) ?? undefined });
      else setErros({ geral: mensagemDeErro(e) ?? undefined });
    } finally {
      setSalvando(false);
    }
  }

  return (
    <form
      noValidate
      onSubmit={(e) => {
        e.preventDefault();
        void enviar();
      }}
      className="flex flex-col gap-4"
    >
      {readmitindo ? (
        <div className="anima-subir flex flex-col gap-3 rounded-2xl bg-primaria-fundo p-4">
          <p className="flex items-center gap-2 font-semibold text-primaria">
            <RotateCcw aria-hidden className="size-4.5" />
            Readmissão de {readmitindo.nome}
          </p>
          <p className="text-sm text-texto-suave">
            O vínculo novo veio do último{readmitindo.ultimo_cargo && ` (${readmitindo.ultimo_cargo})`}: confira e ajuste. Telefone e endereço
            são {readmitindo.encerramento ? `de ${readmitindo.encerramento.slice(0, 4)}` : "do vínculo anterior"}: confirme no perfil depois.
          </p>
          {readmitindo.situacao === "desconhecida" && (
            <div className="flex flex-col gap-2 rounded-xl bg-superficie p-3">
              <p className="text-sm font-medium">O vínculo anterior ficou sem data de encerramento. Quando terminou?</p>
              {!fimDesconhecido && <CampoData rotulo="Fim do vínculo anterior" valor={fimAnterior} aoMudar={setFimAnterior} />}
              <label className="flex items-center justify-between gap-3 text-sm text-texto-suave">
                Não se sabe a data
                <Interruptor rotulo="Não se sabe a data" ligado={fimDesconhecido} aoMudar={setFimDesconhecido} />
              </label>
            </div>
          )}
          <button
            type="button"
            onClick={() => setReadmitindo(null)}
            className="flex w-fit items-center gap-1.5 text-sm font-semibold text-primaria hover:underline"
          >
            <ArrowLeft aria-hidden className="size-4" />
            Não é readmissão
          </button>
        </div>
      ) : (
        <>
          <Campo
            rotulo="Nome"
            autoComplete="off"
            data-autofocus
            value={nome}
            erro={erros.nome}
            dica="Ao digitar, procuramos quem já passou pela casa."
            onChange={(e) => setNome(e.target.value)}
          />
          <Campo
            rotulo="CPF (opcional)"
            inputMode="numeric"
            autoComplete="off"
            value={cpf}
            erro={erros.cpf}
            onChange={(e) => setCpf(mascararCpf(e.target.value))}
            onBlur={() => setErros((x) => ({ ...x, cpf: digitos && !cpfValido(digitos) ? "CPF inválido. Confira os dígitos." : undefined }))}
          />
          <div aria-live="polite" className="flex flex-col gap-2">
            {busca.isFetching && achados.length === 0 && (
              <p className="flex items-center gap-2 text-sm text-texto-fraco">
                <Search aria-hidden className="size-4" />
                Procurando…
              </p>
            )}
            {achados.map((c) => (
              <Achado
                key={c.id}
                c={c}
                aoReadmitir={() => escolherReadmissao(c)}
                aoDescartar={() => setDescartados((l) => [...l, c.id])}
              />
            ))}
          </div>
        </>
      )}

      <Segmentos
        rotulo="Tipo de vínculo"
        opcoes={TIPOS.map((t) => ({ valor: t, rotulo: ROTULO_VINCULO[t] }))}
        valor={vinculo.tipo}
        aoMudar={(tipo) => setVinculo((v) => ({ ...v, tipo }))}
        className="w-full"
      />
      {vinculo.tipo === "contrato" && (
        <Campo
          rotulo="Especialidade"
          placeholder="Fisioterapia, nutrição…"
          value={vinculo.especialidade}
          erro={erros.especialidade}
          onChange={(e) => setVinculo((v) => ({ ...v, especialidade: e.target.value }))}
        />
      )}
      <div className="grid gap-4 sm:grid-cols-2">
        {vinculo.tipo !== "externo_extra" && (
          <CampoData
            rotulo={readmitindo ? "Início do novo vínculo" : "Admissão"}
            valor={vinculo.inicio}
            aoMudar={(inicio) => setVinculo((v) => ({ ...v, inicio }))}
          />
        )}
        <CargoEquipe vinculo={vinculo} aoMudar={setVinculo} erroCargo={erros.cargo} />
      </div>
      {!readmitindo && (
        <Campo rotulo="Telefone (opcional)" inputMode="tel" autoComplete="off" value={telefone} onChange={(e) => setTelefone(e.target.value)} />
      )}

      {erros.geral && <Aviso tom="perigo">{erros.geral}</Aviso>}
      <div className="flex justify-end gap-2 pt-1">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao type="submit" carregando={salvando}>
          {readmitindo ? "Readmitir" : "Cadastrar"}
        </Botao>
      </div>
    </form>
  );
}

function Rotulado({ rotulo, erro, children }: { rotulo: string; erro?: string | undefined; children: ReactNode }) {
  const id = useId();
  return (
    <div className="flex flex-col gap-1.5">
      <span id={id} aria-hidden className="text-sm font-medium text-texto-suave">
        {rotulo}
      </span>
      {children}
      {erro && (
        <p role="alert" className="text-sm text-perigo">
          {erro}
        </p>
      )}
    </div>
  );
}

function CargoEquipe({ vinculo, aoMudar, erroCargo }: { vinculo: Vinculo; aoMudar: (f: (v: Vinculo) => Vinculo) => void; erroCargo?: string | undefined }) {
  const { data: cargos } = useQuery(consultaCargos);
  const { data: equipes } = useQuery(consultaEquipes);
  const externo = vinculo.tipo === "externo_extra";
  return (
    <>
      <Rotulado rotulo={externo ? "Cargo (opcional)" : "Cargo"} erro={erroCargo}>
        <Seletor
          rotulo="Cargo"
          opcoes={(cargos ?? []).map((c) => ({ valor: c.id, rotulo: c.nome }))}
          valor={vinculo.cargo}
          aoMudar={(cargo) => aoMudar((v) => ({ ...v, cargo }))}
        />
      </Rotulado>
      {!externo && (
        <Rotulado rotulo="Equipe">
          <Seletor
            rotulo="Equipe"
            opcoes={[
              ...(equipes ?? []).map((e) => ({ valor: e.id, rotulo: e.codigo, descricao: `Plantão 12x36 · ${e.turno === "N" ? "noturno" : "diurno"}` })),
              { valor: SEM_EQUIPE, rotulo: "Sem equipe", descricao: "Expediente 5x2" },
            ]}
            valor={vinculo.equipe}
            aoMudar={(equipe) => aoMudar((v) => ({ ...v, equipe }))}
          />
        </Rotulado>
      )}
    </>
  );
}

/** "Encontramos…": quem já passou pela casa (readmitir) ou quem ainda está nela (abrir o perfil). */
function Achado({ c, aoReadmitir, aoDescartar }: { c: Candidato; aoReadmitir: () => void; aoDescartar: () => void }) {
  const ativo = c.situacao === "ativo";
  return (
    <div className="anima-subir flex flex-col gap-2.5 rounded-2xl bg-aviso-fundo p-3.5">
      <p className="flex gap-2 text-sm">
        <UserRoundCheck aria-hidden className="mt-0.5 size-4.5 shrink-0 text-aviso" />
        <span>
          {ativo ? (
            <>
              <strong className="font-semibold">{c.nome}</strong> já está na equipe{c.ultimo_cargo && ` · ${c.ultimo_cargo}`}
            </>
          ) : (
            <>
              Encontramos <strong className="font-semibold">{c.nome}</strong>
              {c.situacao === "desconhecida"
                ? " · encerramento sem data"
                : c.encerramento && ` · desligamento em ${formatarData(c.encerramento)}`}
              {c.ultimo_cargo && ` · último cargo ${c.ultimo_cargo}`}
            </>
          )}
          {c.ultimo_tipo && <EtiquetaVinculo tipo={c.ultimo_tipo} className="ml-2 h-5 align-middle" />}
        </span>
      </p>
      <div className="flex flex-wrap gap-2">
        {ativo ? (
          <Link
            to="/pessoas/$id"
            params={{ id: c.id }}
            className="inline-flex h-8 items-center rounded-lg bg-texto/8 px-3 text-sm font-semibold transition-colors hover:bg-texto/12"
          >
            Abrir perfil
          </Link>
        ) : (
          <Botao tamanho="pequeno" onClick={aoReadmitir}>
            Readmitir
          </Botao>
        )}
        <Botao variante="secundaria" tamanho="pequeno" onClick={aoDescartar}>
          É outra pessoa
        </Botao>
      </div>
    </div>
  );
}
