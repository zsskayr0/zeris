import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { ArrowLeft, RotateCcw, Search, UserRoundCheck } from "lucide-react";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { eErroApi } from "@/api/cliente";
import {
  buscarReadmissao,
  type Candidato,
  chavesPessoas,
  type Cargo,
  consultaCargos,
  consultaEquipes,
  consultaMatriculaSugerida,
  criarPessoa,
  type NovaPessoa as CorpoNovaPessoa,
  readmitir as registrarReadmissao,
  ROTULO_ESCALA,
  ROTULO_TURNO,
  ROTULO_VINCULO,
  type TipoVinculo,
} from "@/api/pessoas";
import { chavesQuadro } from "@/api/quadro";
import { escalaDeOpcao, opcaoDeEscala } from "@/componentes/pessoas/edicao";
import { EtiquetaVinculo } from "@/componentes/pessoas/etiquetas";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { CampoData } from "@/componentes/ui/data";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Segmentos } from "@/componentes/ui/segmentos";
import { Seletor } from "@/componentes/ui/seletor";
import { cpfValido, mascararCpf, soDigitos } from "@/lib/cpf";
import { formatarData, hoje } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";

const TIPOS: TipoVinculo[] = ["clt", "informal", "contrato", "externo_extra"];
/** Fora do plantão, sem turno definido. */
const SEM_EQUIPE = "expediente_5x2:";

/** Espera a pessoa parar de digitar antes de buscar. */
function useAtrasado<T>(valor: T, ms = 250): T {
  const [v, setV] = useState(valor);
  useEffect(() => {
    const t = setTimeout(() => setV(valor), ms);
    return () => clearTimeout(t);
  }, [valor, ms]);
  return v;
}

/** `escala`: opção do seletor (`equipe:<id>` ou `<tipo>:<turno>`, ver `opcaoDeEscala`). */
type Vinculo = {
  tipo: TipoVinculo;
  especialidade: string;
  inicio: string;
  cargo: string;
  escala: string;
};
type CampoComErro = "nome" | "cpf" | "matricula" | "cargo" | "especialidade" | "telefone" | "pix" | "geral";

/**
 * Novo cadastro e readmissão (ZERIS-FRONTEND §3.3). O nome (ou o CPF) busca enquanto se digita; se a pessoa já
 * passou pela casa: "Encontramos… [Readmitir] [É outra pessoa]". A readmissão abre um vínculo novo, pré-preenchido.
 */
/**
 * `rapido` (quadro de equipes): o título vira "Novo funcionário" e, ao salvar, fica onde está e o aviso oferece
 * "Abrir ficha completa".
 */
export function NovaPessoa({ aberto, aoFechar, rapido = false }: { aberto: boolean; aoFechar: () => void; rapido?: boolean }) {
  return (
    <Dialogo aberto={aberto} aoFechar={aoFechar} titulo={rapido ? "Novo funcionário" : "Nova pessoa"} className="md:w-xl">
      <Formulario aoFechar={aoFechar} rapido={rapido} />
    </Dialogo>
  );
}

function Formulario({ aoFechar, rapido }: { aoFechar: () => void; rapido: boolean }) {
  const qc = useQueryClient();
  const navigate = useNavigate();
  const avisar = useAvisar();
  // Uma chave por abertura: repetir o envio (rede instável, clique duplo) não cria duas pessoas.
  const [chave] = useState(() => crypto.randomUUID());
  const [nome, setNome] = useState("");
  const [cpf, setCpf] = useState("");
  // null = ainda não tocada: mostra a sugestão do servidor e, se ficar assim, deixa o servidor escolher (sem corrida).
  const [matricula, setMatricula] = useState<string | null>(null);
  const sugerida = useQuery(consultaMatriculaSugerida).data?.matricula;
  const [telefone, setTelefone] = useState("");
  const [pix, setPix] = useState("");
  const [vinculo, setVinculo] = useState<Vinculo>({
    tipo: "clt",
    especialidade: "",
    inicio: hoje(),
    cargo: "",
    escala: SEM_EQUIPE,
  });
  // O que a pessoa escolheu à mão não é sobrescrito pelos padrões do cargo.
  const tocado = useRef({ tipo: false, escala: false });
  const [sugeridoPeloCargo, setSugeridoPeloCargo] = useState(false);
  const [descartados, setDescartados] = useState<string[]>([]);
  const [readmitindo, setReadmitindo] = useState<Candidato | null>(null);
  const [erros, setErros] = useState<Partial<Record<CampoComErro, string>>>({});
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

  /** Pré-preenche o vínculo novo com a sugestão do servidor (o último vínculo); tudo continua editável. */
  function escolherReadmissao(c: Candidato) {
    const s = c.sugestao;
    setReadmitindo(c);
    setNome(c.nome);
    setVinculo((v) => ({
      ...v,
      tipo: s?.tipo ?? v.tipo,
      cargo: s?.cargo_id ?? "",
      escala: s?.tipo_escala
        ? opcaoDeEscala({
            tipo: s.tipo_escala,
            equipe: s.equipe_id ? { id: s.equipe_id } : null,
            turno: s.turno ?? null,
          })
        : SEM_EQUIPE,
      especialidade: s?.especialidade ?? "",
    }));
  }

  const externo = vinculo.tipo === "externo_extra";

  function validar(): boolean {
    const e: typeof erros = {};
    if (!readmitindo && !nome.trim()) e.nome = "Informe o nome.";
    if (!readmitindo && digitos && !cpfValido(digitos)) e.cpf = "CPF inválido. Confira os dígitos.";
    if (matricula && !/^[1-9]\d{0,6}$/.test(matricula)) e.matricula = "Use um número de 1 a 9999999.";
    if ((vinculo.tipo === "clt" || vinculo.tipo === "informal") && !vinculo.cargo) e.cargo = "Escolha o cargo.";
    if (vinculo.tipo === "contrato" && !vinculo.especialidade.trim()) e.especialidade = "Informe a especialidade.";
    // O externo é pago por PIX e chamado por telefone (o servidor exige os dois).
    if (externo && !readmitindo && !telefone.trim()) e.telefone = "Informe o telefone do externo.";
    if (externo && !readmitindo && !pix.trim()) e.pix = "Informe a chave PIX.";
    setErros(e);
    return Object.keys(e).length === 0;
  }

  async function enviar() {
    if (!validar()) return;
    setSalvando(true);
    const escala = escalaDeOpcao(vinculo.escala);
    // O externo não tem cargo, escala nem salário; a admissão é opcional para ele.
    const numero = matricula ? Number(matricula) : null;
    const novo = externo
      ? { tipo: vinculo.tipo, inicio: null, matricula: numero }
      : {
          tipo: vinculo.tipo,
          matricula: numero,
          inicio: vinculo.inicio,
          cargo_id: vinculo.cargo || null,
          tipo_escala: escala.tipo,
          equipe_id: escala.equipe_id ?? null,
          turno: escala.turno ?? null,
          especialidade: vinculo.tipo === "contrato" ? vinculo.especialidade.trim() : null,
        };
    const pessoa: CorpoNovaPessoa = {
      ...novo,
      nome: nome.trim(),
      cpf: digitos || null,
      telefone: telefone.trim() || null,
      ...(externo ? { pix_chave: pix.trim() } : {}),
    };
    try {
      const { id } = readmitindo ? await registrarReadmissao(readmitindo.id, novo, chave) : await criarPessoa(pessoa, chave);
      void qc.invalidateQueries({ queryKey: chavesPessoas.todas });
      // Primeiro sai do diálogo: o aviso nasce na camada de baixo, e não dentro da janela que está fechando.
      const texto = readmitindo ? "Readmissão registrada." : "Pessoa cadastrada.";
      if (rapido) {
        void qc.invalidateQueries({ queryKey: chavesQuadro.todos });
        aoFechar();
        avisar(texto, "sucesso", { acao: { rotulo: "Abrir ficha completa", aoClicar: () => void navigate({ to: "/pessoas/$id", params: { id } }) } });
        return;
      }
      await navigate({ to: "/pessoas/$id", params: { id } });
      avisar(texto);
    } catch (e) {
      if (eErroApi(e, 409, "cpf_em_uso")) setErros({ cpf: "Já existe uma pessoa com este CPF." });
      else if (eErroApi(e, 409, "matricula_em_uso") || eErroApi(e, 409, "matricula_ja_usada")) {
        // Números não voltam a ser usados: devolve o campo à sugestão nova, para o usuário só confirmar.
        setErros({ matricula: `A matrícula #${matricula ?? sugerida} já foi usada. Sugerimos a próxima livre.` });
        setMatricula(null);
        void qc.invalidateQueries({ queryKey: consultaMatriculaSugerida.queryKey });
      }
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
            O vínculo novo veio do último
            {readmitindo.ultimo_vinculo?.cargo && ` (${readmitindo.ultimo_vinculo.cargo.nome})`}: confira e ajuste. Telefone e endereço são{" "}
            {readmitindo.ultimo_vinculo?.encerramento ? `de ${readmitindo.ultimo_vinculo.encerramento.slice(0, 4)}` : "do vínculo anterior"}: confirme
            no perfil depois.
          </p>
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
          <div className="grid gap-4 sm:grid-cols-2">
            <Campo
              rotulo="CPF (opcional)"
              inputMode="numeric"
              autoComplete="off"
              value={cpf}
              erro={erros.cpf}
              onChange={(e) => setCpf(mascararCpf(e.target.value))}
              onBlur={() =>
                setErros((x) => ({
                  ...x,
                  cpf: digitos && !cpfValido(digitos) ? "CPF inválido. Confira os dígitos." : undefined,
                }))
              }
            />
          </div>
          <div aria-live="polite" className="flex flex-col gap-2">
            {busca.isFetching && achados.length === 0 && (
              <p className="flex items-center gap-2 text-sm text-texto-fraco">
                <Search aria-hidden className="size-4" />
                Procurando…
              </p>
            )}
            {achados.map((c) => (
              <Achado key={c.id} c={c} aoReadmitir={() => escolherReadmissao(c)} aoDescartar={() => setDescartados((l) => [...l, c.id])} />
            ))}
          </div>
        </>
      )}

      <Segmentos
        rotulo="Tipo de vínculo"
        opcoes={TIPOS.map((t) => ({ valor: t, rotulo: ROTULO_VINCULO[t] }))}
        valor={vinculo.tipo}
        aoMudar={(tipo) => {
          tocado.current.tipo = true;
          setVinculo((v) => ({ ...v, tipo }));
        }}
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
        <Campo
          rotulo="Matrícula"
          inputMode="numeric"
          autoComplete="off"
          value={matricula ?? (sugerida && !externo ? String(sugerida) : "")}
          placeholder={externo ? "Sem matrícula" : "Próxima livre"}
          erro={erros.matricula}
          dica={
            externo
              ? "Externo fica sem número, se você não informar um."
              : readmitindo
                ? "Número novo; os antigos ficam no perfil."
                : "O próximo livre. Pode trocar só agora."
          }
          onChange={(e) => setMatricula(e.target.value.replace(/\D/g, ""))}
        />
        {!externo && (
          <CargoEquipe
            vinculo={vinculo}
            aoMudar={(f) => {
              tocado.current.escala = true;
              setVinculo(f);
            }}
            aoEscolherCargo={(c) => {
              const r = aplicarPadroes(vinculo, c, tocado.current);
              setVinculo(r.vinculo);
              setSugeridoPeloCargo(r.mudou);
            }}
            sugerido={sugeridoPeloCargo}
            erroCargo={erros.cargo}
          />
        )}
      </div>
      {!readmitindo && (
        <div className="grid gap-4 sm:grid-cols-2">
          <Campo
            rotulo={externo ? "Telefone" : "Telefone (opcional)"}
            inputMode="tel"
            autoComplete="off"
            value={telefone}
            erro={erros.telefone}
            onChange={(e) => setTelefone(e.target.value)}
          />
          {externo && <Campo rotulo="Chave PIX" autoComplete="off" value={pix} erro={erros.pix} onChange={(e) => setPix(e.target.value)} />}
        </div>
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

/**
 * Padrões do cargo na escolha: o vínculo padrão vira o tipo e o regime vira a escala (expediente ou jornada; o plantão
 * pede a equipe, então a escolha fica com a pessoa). Não mexe no que já foi escolhido à mão.
 */
function aplicarPadroes(v: Vinculo, c: Cargo | undefined, tocado: { tipo: boolean; escala: boolean }) {
  const n: Vinculo = { ...v, cargo: c?.id ?? "" };
  const p = c?.padroes;
  if (p?.vinculo_padrao && !tocado.tipo && TIPOS.includes(p.vinculo_padrao) && p.vinculo_padrao !== "externo_extra") n.tipo = p.vinculo_padrao;
  if (p?.regime && !tocado.escala) {
    if (p.regime === "expediente_5x2") n.escala = SEM_EQUIPE;
    else if (p.regime === "jornada_programada") n.escala = "jornada_programada:";
  }
  return { vinculo: n, mudou: n.tipo !== v.tipo || n.escala !== v.escala };
}

function CargoEquipe({
  vinculo,
  aoMudar,
  aoEscolherCargo,
  sugerido,
  erroCargo,
}: {
  vinculo: Vinculo;
  aoMudar: (f: (v: Vinculo) => Vinculo) => void;
  aoEscolherCargo: (c: Cargo | undefined) => void;
  sugerido: boolean;
  erroCargo?: string | undefined;
}) {
  const { data: cargos } = useQuery(consultaCargos);
  const { data: equipes } = useQuery(consultaEquipes);
  return (
    <>
      <Rotulado rotulo={vinculo.tipo === "contrato" ? "Cargo (opcional)" : "Cargo"} erro={erroCargo}>
        <Seletor
          rotulo="Cargo"
          opcoes={(cargos ?? []).filter((c) => c.ativo).map((c) => ({ valor: c.id, rotulo: c.nome }))}
          valor={vinculo.cargo}
          aoMudar={(id) => aoEscolherCargo(cargos?.find((c) => c.id === id))}
        />
      </Rotulado>
      <Rotulado rotulo="Equipe">
        <Seletor
          rotulo="Equipe"
          opcoes={[
            ...(equipes ?? [])
              .filter((e) => e.ativa)
              .map((e) => ({
                valor: `equipe:${e.id}`,
                rotulo: e.codigo,
                descricao: `Plantão 12x36 · ${ROTULO_TURNO[e.turno]}`,
              })),
            {
              valor: SEM_EQUIPE,
              rotulo: "Sem equipe",
              descricao: ROTULO_ESCALA.expediente_5x2,
            },
            {
              valor: "jornada_programada:",
              rotulo: ROTULO_ESCALA.jornada_programada,
              descricao: "Dias e horários combinados",
            },
          ]}
          valor={vinculo.escala}
          aoMudar={(escala) => aoMudar((v) => ({ ...v, escala }))}
        />
      </Rotulado>
      {sugerido && <p className="text-sm text-texto-fraco sm:col-span-2">Tipo de vínculo e escala preenchidos pelo cargo. Pode trocar.</p>}
    </>
  );
}

/** "Encontramos…": quem já passou pela casa (readmitir) ou quem ainda está nela (abrir o perfil). */
function Achado({ c, aoReadmitir, aoDescartar }: { c: Candidato; aoReadmitir: () => void; aoDescartar: () => void }) {
  const u = c.ultimo_vinculo;
  // Vínculo aberto: ainda está na casa (ou com admissão marcada). Readmitir só depois de desligar, no perfil.
  const ativo = u?.aberto === true;
  return (
    <div className="anima-subir flex flex-col gap-2.5 rounded-2xl bg-aviso-fundo p-3.5">
      <p className="flex gap-2 text-sm">
        <UserRoundCheck aria-hidden className="mt-0.5 size-4.5 shrink-0 text-aviso" />
        <span>
          {ativo ? (
            <>
              <strong className="font-semibold">{c.nome}</strong> já está na equipe{u?.cargo && ` · ${u.cargo.nome}`}
            </>
          ) : (
            <>
              Encontramos <strong className="font-semibold">{c.nome}</strong>
              {u?.encerramento_desconhecido ? " · encerramento sem data" : u?.encerramento && ` · desligamento em ${formatarData(u.encerramento)}`}
              {u?.cargo && ` · último cargo ${u.cargo.nome}`}
            </>
          )}
          {c.coincidencia === "cpf" && " · mesmo CPF"}
          {u && <EtiquetaVinculo tipo={u.tipo} className="ml-2 h-5 align-middle" />}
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
