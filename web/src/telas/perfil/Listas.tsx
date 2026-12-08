// Abas de listas do perfil (F1, fatia 1b, spec §5.5 a §5.7): dependentes, benefícios, férias e afastamentos.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { CircleStop, Palmtree, Stethoscope } from "lucide-react";
import { type ReactNode, useState } from "react";
import {
  alterarBeneficio,
  type Beneficio,
  consultaTiposOcorrencia,
  criarBeneficio,
  criarDependente,
  criarOcorrencia,
  type Dependente,
  excluirDependente,
  excluirOcorrencia,
  type Ocorrencia,
  opcoesDe,
  type PerfilCompleto,
  type RelacaoDependente,
  revelarFicha,
  ROTULO_BENEFICIO,
  ROTULO_RELACAO,
  type TipoBeneficio,
  type TipoOcorrencia,
  type VinculoCompleto,
} from "@/api/ficha";
import { chavesPessoas } from "@/api/pessoas";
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
import { formatarData, formatarDataCurta, hoje, idade, somarDias } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { cn } from "@/lib/utils";
import { Bloco, BotaoAdicionar, Excluir, Revelar, Vazio } from "./comum";

/** O vínculo que recebe os registros novos: o aberto. */
const vinculoAberto = (p: PerfilCompleto) => p.vinculos.find((v) => v.encerramento == null && !v.encerramento_desconhecido);

/** Formulário de diálogo com os botões de sempre; `enviar` devolve a mensagem de sucesso. */
function FormDialogo({
  aberto,
  aoFechar,
  titulo,
  rotuloEnviar,
  validar,
  enviar,
  pessoaId,
  children,
}: {
  aberto: boolean;
  aoFechar: () => void;
  titulo: string;
  rotuloEnviar: string;
  validar: () => boolean;
  /** Recebe a chave de idempotência do envio (a mesma nas novas tentativas; renovada depois do sucesso). */
  enviar: (chave: string) => Promise<string>;
  pessoaId: string;
  children: ReactNode;
}) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);
  const [chave, setChave] = useState(() => crypto.randomUUID());
  return (
    <Dialogo aberto={aberto} aoFechar={aoFechar} titulo={titulo} className="md:w-lg">
      <form
        noValidate
        onSubmit={(ev) => {
          ev.preventDefault();
          setErro(null);
          if (!validar()) return;
          setSalvando(true);
          enviar(chave)
            .then((msg) => {
              setChave(crypto.randomUUID());
              void qc.invalidateQueries({ queryKey: chavesPessoas.perfil(pessoaId) });
              aoFechar();
              avisar(msg);
            })
            .catch((e: unknown) => setErro(mensagemDeErro(e)))
            .finally(() => setSalvando(false));
        }}
        className="flex flex-col gap-4"
      >
        {children}
        {erro && <Aviso tom="perigo">{erro}</Aviso>}
        <div className="flex justify-end gap-2">
          <Botao variante="fantasma" onClick={aoFechar}>
            Cancelar
          </Botao>
          <Botao type="submit" carregando={salvando}>
            {rotuloEnviar}
          </Botao>
        </div>
      </form>
    </Dialogo>
  );
}

// ---------------------------------------------------------------------------------------------- Dependentes

export function Dependentes({ p, podeEditar }: { p: PerfilCompleto; podeEditar: boolean }) {
  const [novo, setNovo] = useState(false);
  const hj = hoje();
  if (!p.visivel.pessoal)
    return (
      <Bloco titulo="Dependentes">
        <Vazio>Seu acesso não inclui os dependentes.</Vazio>
      </Bloco>
    );
  return (
    <Bloco titulo="Dependentes" acao={podeEditar && <BotaoAdicionar onClick={() => setNovo(true)}>Adicionar dependente</BotaoAdicionar>}>
      {p.dependentes.length === 0 ? (
        <Vazio>Nenhum dependente registrado.</Vazio>
      ) : (
        <ul className="flex flex-col divide-y divide-borda">
          {p.dependentes.map((d) => (
            <ItemDependente key={d.id} d={d} p={p} hj={hj} podeEditar={podeEditar} />
          ))}
        </ul>
      )}
      <NovoDependente aberto={novo} aoFechar={() => setNovo(false)} pessoaId={p.id} />
    </Bloco>
  );
}

function ItemDependente({ d, p, hj, podeEditar }: { d: Dependente; p: PerfilCompleto; hj: string; podeEditar: boolean }) {
  const [cpf, setCpf] = useState<string | null>(null);
  return (
    <li className="flex flex-wrap items-center gap-x-4 gap-y-1 py-3">
      <span className="flex min-w-48 flex-1 flex-col">
        <span className="font-medium">{d.nome}</span>
        <span className="text-sm text-texto-suave">{ROTULO_RELACAO[d.relacao]}</span>
      </span>
      <dl className="flex flex-wrap items-center gap-x-6 gap-y-1 text-sm">
        <div className="flex flex-col">
          <dt className="text-xs text-texto-fraco">Nascimento</dt>
          <dd className="tabular-nums">{d.data_nascimento ? formatarData(d.data_nascimento) : "—"}</dd>
        </div>
        {d.data_nascimento && (
          <div className="flex flex-col">
            <dt className="text-xs text-texto-fraco">Idade</dt>
            <dd>{d.idade ?? idade(d.data_nascimento, hj)} anos</dd>
          </div>
        )}
        <div className="flex flex-col">
          <dt className="text-xs text-texto-fraco">CPF</dt>
          <dd className="flex items-center gap-1">
            {cpf ? (
              <span className="font-mono tabular-nums">{cpf}</span>
            ) : d.cpf_mascarado ? (
              <>
                <span className="font-mono text-texto-suave tabular-nums">{d.cpf_mascarado}</span>
                <Revelar rotulo="Revelar" pedir={() => revelarFicha(p.id, "dependente_cpf", d.id)} aoRevelar={(r) => setCpf(r.cpf ? mascararCpf(r.cpf) : "—")} />
              </>
            ) : (
              <span className="text-texto-fraco">—</span>
            )}
          </dd>
        </div>
      </dl>
      {podeEditar && (
        <Excluir
          rotulo={`Excluir dependente ${d.nome}`}
          titulo="Excluir dependente"
          descricao={
            <>
              <strong className="text-texto">{d.nome}</strong> deixa de constar como dependente de {p.nome}.
            </>
          }
          pessoaId={p.id}
          excluir={() => excluirDependente(d.id)}
          sucesso="Dependente excluído."
        />
      )}
    </li>
  );
}

function NovoDependente({ aberto, aoFechar, pessoaId }: { aberto: boolean; aoFechar: () => void; pessoaId: string }) {
  const [nome, setNome] = useState("");
  const [relacao, setRelacao] = useState<RelacaoDependente>("filho");
  const [nascimento, setNascimento] = useState<string | null>(null);
  const [cpf, setCpf] = useState("");
  const [erros, setErros] = useState<{ nome?: string; cpf?: string }>({});
  return (
    <FormDialogo
      aberto={aberto}
      aoFechar={aoFechar}
      titulo="Novo dependente"
      rotuloEnviar="Adicionar"
      pessoaId={pessoaId}
      validar={() => {
        const e: typeof erros = {};
        if (!nome.trim()) e.nome = "Informe o nome.";
        if (cpf && !cpfValido(cpf)) e.cpf = "CPF inválido. Confira os dígitos.";
        setErros(e);
        return Object.keys(e).length === 0;
      }}
      enviar={async (chave) => {
        await criarDependente(pessoaId, { nome: nome.trim(), relacao, data_nascimento: nascimento, cpf: soDigitos(cpf) || null }, chave);
        setNome("");
        setCpf("");
        setNascimento(null);
        return "Dependente adicionado.";
      }}
    >
      <Campo rotulo="Nome" autoComplete="off" data-autofocus value={nome} erro={erros.nome} onChange={(e) => setNome(e.target.value)} />
      <Segmentos rotulo="Relação" opcoes={opcoesDe(ROTULO_RELACAO)} valor={relacao} aoMudar={setRelacao} className="w-full" />
      <div className="grid gap-4 sm:grid-cols-2">
        <CampoData rotulo="Nascimento (opcional)" valor={nascimento} aoMudar={setNascimento} />
        <Campo rotulo="CPF (opcional)" inputMode="numeric" autoComplete="off" value={cpf} erro={erros.cpf} onChange={(e) => setCpf(mascararCpf(e.target.value))} />
      </div>
    </FormDialogo>
  );
}

// ---------------------------------------------------------------------------------------------- Benefícios

export function Beneficios({ p, podeEditar }: { p: PerfilCompleto; podeEditar: boolean }) {
  const [novo, setNovo] = useState(false);
  const hj = hoje();
  const aberto = vinculoAberto(p);
  if (!p.visivel.beneficios)
    return (
      <Bloco titulo="Benefícios">
        <Vazio>Seu acesso não inclui os benefícios.</Vazio>
      </Bloco>
    );
  const todos = p.vinculos.flatMap((v) => v.beneficios.map((b) => ({ b, v })));
  const vigentes = todos.filter(({ b }) => b.fim == null || b.fim >= hj);
  const antigos = todos.filter(({ b }) => b.fim != null && b.fim < hj);
  return (
    <div className="flex flex-col gap-4">
      <Bloco titulo="Benefícios" acao={podeEditar && aberto && <BotaoAdicionar onClick={() => setNovo(true)}>Adicionar benefício</BotaoAdicionar>}>
        {vigentes.length === 0 ? (
          <Vazio>Nenhum benefício vigente.</Vazio>
        ) : (
          <ul className="flex flex-col divide-y divide-borda">
            {vigentes.map(({ b }) => (
              <ItemBeneficio key={b.id} b={b} p={p} podeEditar={podeEditar} />
            ))}
          </ul>
        )}
        <p className="pt-2 text-xs text-texto-fraco">Elegibilidade e valores entram no fechamento (F3). Aqui fica só o registro.</p>
      </Bloco>
      {antigos.length > 0 && (
        <Bloco titulo="Histórico de benefícios">
          <ul className="flex flex-col divide-y divide-borda">
            {antigos.map(({ b }) => (
              <ItemBeneficio key={b.id} b={b} p={p} podeEditar={false} />
            ))}
          </ul>
        </Bloco>
      )}
      {aberto && <NovoBeneficio aberto={novo} aoFechar={() => setNovo(false)} pessoaId={p.id} v={aberto} />}
    </div>
  );
}

function ItemBeneficio({ b, p, podeEditar }: { b: Beneficio; p: PerfilCompleto; podeEditar: boolean }) {
  const [encerrando, setEncerrando] = useState(false);
  const [fim, setFim] = useState(hoje());
  const detalhes = [b.modalidade, b.quantidade != null ? `quantidade ${b.quantidade}` : null].filter(Boolean).join(" · ");
  return (
    <li className="flex flex-wrap items-center gap-x-4 gap-y-1 py-3">
      <span className="flex min-w-48 flex-1 flex-col">
        <span className="font-medium">
          {ROTULO_BENEFICIO[b.tipo]}
          {detalhes && <span className="font-normal text-texto-suave"> · {detalhes}</span>}
        </span>
        {b.descricao && <span className="text-sm text-texto-suave">{b.descricao}</span>}
      </span>
      <span className="text-sm text-texto-suave tabular-nums">
        desde {formatarDataCurta(b.inicio)}
        {b.fim && ` até ${formatarDataCurta(b.fim)}`}
      </span>
      {podeEditar && !b.fim && (
        <Botao variante="fantasma" tamanho="pequeno" onClick={() => setEncerrando(true)} aria-label={`Encerrar ${ROTULO_BENEFICIO[b.tipo]}`}>
          <CircleStop aria-hidden className="size-4" />
          Encerrar
        </Botao>
      )}
      <FormDialogo
        aberto={encerrando}
        aoFechar={() => setEncerrando(false)}
        titulo={`Encerrar ${ROTULO_BENEFICIO[b.tipo].toLocaleLowerCase("pt-BR")}`}
        rotuloEnviar="Encerrar"
        pessoaId={p.id}
        validar={() => true}
        enviar={async () => {
          const { tipo, modalidade, quantidade, descricao, inicio, versao } = b;
          await alterarBeneficio(b.id, { tipo, modalidade, quantidade, descricao, inicio, fim, versao });
          return `Benefício encerrado em ${formatarData(fim)}.`;
        }}
      >
        <p className="text-texto-suave">O registro continua no histórico.</p>
        <CampoData rotulo="Último dia" valor={fim} aoMudar={setFim} />
      </FormDialogo>
    </li>
  );
}

function NovoBeneficio({ aberto, aoFechar, pessoaId, v }: { aberto: boolean; aoFechar: () => void; pessoaId: string; v: VinculoCompleto }) {
  const [tipo, setTipo] = useState<TipoBeneficio>("vt");
  const [modalidade, setModalidade] = useState("");
  const [quantidade, setQuantidade] = useState("");
  const [descricao, setDescricao] = useState("");
  const [inicio, setInicio] = useState(hoje());
  const [erroDescricao, setErroDescricao] = useState<string>();
  return (
    <FormDialogo
      aberto={aberto}
      aoFechar={aoFechar}
      titulo="Novo benefício"
      rotuloEnviar="Adicionar"
      pessoaId={pessoaId}
      validar={() => {
        const falta = tipo === "outro" && !descricao.trim();
        setErroDescricao(falta ? "Descreva o benefício." : undefined);
        return !falta;
      }}
      enviar={async (chave) => {
        await criarBeneficio(v.id, {
          tipo,
          modalidade: modalidade.trim() || null,
          quantidade: quantidade ? Number(quantidade) : null,
          descricao: descricao.trim() || null,
          inicio,
        }, chave);
        return "Benefício adicionado.";
      }}
    >
      <Segmentos rotulo="Tipo" opcoes={opcoesDe(ROTULO_BENEFICIO)} valor={tipo} aoMudar={setTipo} className="w-full" />
      <div className="grid gap-4 sm:grid-cols-2">
        <Campo rotulo="Modalidade (opcional)" placeholder="Cartão, cesta…" autoComplete="off" value={modalidade} onChange={(e) => setModalidade(e.target.value)} />
        <Campo rotulo="Quantidade (opcional)" inputMode="numeric" autoComplete="off" value={quantidade} onChange={(e) => setQuantidade(e.target.value.replace(/\D/g, ""))} />
      </div>
      <Campo
        rotulo={tipo === "outro" ? "Descrição" : "Descrição (opcional)"}
        autoComplete="off"
        value={descricao}
        erro={erroDescricao}
        onChange={(e) => setDescricao(e.target.value)}
      />
      <CampoData rotulo="A partir de" valor={inicio} aoMudar={setInicio} />
    </FormDialogo>
  );
}

// ---------------------------------------------------------------------------------------------- Férias e afastamentos

export function FeriasAfastamentos({ p, podeEditar }: { p: PerfilCompleto; podeEditar: boolean }) {
  const [novo, setNovo] = useState<"ferias" | "afastamento" | null>(null);
  const { data: tipos } = useQuery({ ...consultaTiposOcorrencia, enabled: podeEditar });
  const aberto = vinculoAberto(p);
  const tipoFerias = tipos?.find((t) => t.efeito === "ferias" && t.ativo);
  const hj = hoje();
  const todas = p.vinculos.flatMap((v) => v.ocorrencias);
  const ferias = todas.filter((o) => o.efeito === "ferias");
  const afastamentos = todas.filter((o) => o.efeito === "afastamento");
  const pode = podeEditar && !!aberto;
  return (
    <div className="grid gap-4 lg:grid-cols-2">
      <Bloco titulo="Férias" acao={pode && tipoFerias && <BotaoAdicionar onClick={() => setNovo("ferias")}>Registrar férias</BotaoAdicionar>}>
        {ferias.length === 0 ? <Vazio>Nenhuma férias registrada.</Vazio> : <ListaOcorrencias lista={ferias} p={p} hj={hj} podeEditar={podeEditar} />}
        <p className="pt-2 text-xs text-texto-fraco">Só registro: períodos aquisitivo e concessivo, vencimento e saldo ainda não são calculados.</p>
      </Bloco>
      <Bloco titulo="Afastamentos" acao={pode && <BotaoAdicionar onClick={() => setNovo("afastamento")}>Registrar afastamento</BotaoAdicionar>}>
        {afastamentos.length === 0 ? (
          <Vazio>Nenhum afastamento registrado.</Vazio>
        ) : (
          <ListaOcorrencias lista={afastamentos} p={p} hj={hj} podeEditar={podeEditar} />
        )}
        <p className="pt-2 text-xs text-texto-fraco">Não registre o CID: o motivo fica no documento anexo.</p>
      </Bloco>
      {aberto && novo && (
        <NovaOcorrencia
          efeito={novo}
          aoFechar={() => setNovo(null)}
          pessoaId={p.id}
          v={aberto}
          tipos={(tipos ?? []).filter((t) => t.efeito === novo && t.ativo)}
        />
      )}
    </div>
  );
}

function ListaOcorrencias({ lista, p, hj, podeEditar }: { lista: Ocorrencia[]; p: PerfilCompleto; hj: string; podeEditar: boolean }) {
  return (
    <ul className="flex flex-col divide-y divide-borda">
      {lista.map((o) => {
        const vigente = o.inicio <= hj && (o.fim == null || hj <= o.fim);
        const Icone = o.efeito === "ferias" ? Palmtree : Stethoscope;
        const nome = o.tipo_nome;
        const f = o.ferias;
        return (
          <li key={o.id} className="flex items-start gap-3 py-3">
            <Icone aria-hidden className={cn("mt-0.5 size-4.5 shrink-0", vigente ? "text-info" : "text-texto-fraco")} />
            <span className="flex min-w-0 flex-1 flex-col gap-0.5">
              <span className="flex flex-wrap items-center gap-2 font-medium">
                {nome}
                {vigente && <span className="rounded-full bg-info-fundo px-2 py-0.5 text-xs font-medium text-info">Em curso</span>}
              </span>
              <span className="text-sm tabular-nums">
                {formatarData(o.inicio)} a {o.fim ? formatarData(o.fim) : "sem data de retorno"}
                {f?.dias != null && <span className="text-texto-suave"> · {f.dias} dias</span>}
                {f?.abono_pecuniario && <span className="text-texto-suave"> · com abono pecuniário</span>}
              </span>
              {f?.aquisitivo_inicio && f.aquisitivo_fim && (
                <span className="text-sm text-texto-suave tabular-nums">
                  Período aquisitivo: {formatarDataCurta(f.aquisitivo_inicio)} a {formatarDataCurta(f.aquisitivo_fim)}
                </span>
              )}
              {o.observacao && <span className="text-sm text-texto-suave">{o.observacao}</span>}
            </span>
            {podeEditar && o.completa && (
              <Excluir
                rotulo={`Excluir ${nome.toLocaleLowerCase("pt-BR")} de ${formatarData(o.inicio)}`}
                titulo={`Excluir ${nome.toLocaleLowerCase("pt-BR")}`}
                descricao={`O registro de ${formatarData(o.inicio)} sai do perfil de ${p.nome}. A exclusão fica na auditoria.`}
                pessoaId={p.id}
                excluir={() => excluirOcorrencia(o.id)}
                sucesso="Registro excluído."
              />
            )}
          </li>
        );
      })}
    </ul>
  );
}

function NovaOcorrencia({
  efeito,
  aoFechar,
  pessoaId,
  v,
  tipos,
}: {
  efeito: "ferias" | "afastamento";
  aoFechar: () => void;
  pessoaId: string;
  v: VinculoCompleto;
  tipos: TipoOcorrencia[];
}) {
  const hj = hoje();
  const ferias = efeito === "ferias";
  const [inicio, setInicio] = useState(hj);
  const [fim, setFim] = useState<string | null>(ferias ? somarDias(hj, 29) : null);
  const [tipo, setTipo] = useState(ferias ? (tipos[0]?.id ?? "") : "");
  const [aqIni, setAqIni] = useState<string | null>(null);
  const [aqFim, setAqFim] = useState<string | null>(null);
  const [abono, setAbono] = useState(false);
  const [obs, setObs] = useState("");
  const [erro, setErro] = useState<string | null>(null);
  const dias = fim ? Math.round((Date.parse(`${fim}T12:00:00Z`) - Date.parse(`${inicio}T12:00:00Z`)) / 86_400_000) + 1 : null;
  return (
    <FormDialogo
      aberto
      aoFechar={aoFechar}
      titulo={ferias ? "Registrar férias" : "Registrar afastamento"}
      rotuloEnviar="Registrar"
      pessoaId={pessoaId}
      validar={() => {
        const e = !ferias && !tipo ? "Escolha o tipo de afastamento." : ferias && !fim ? "Informe o fim do gozo." : fim && fim < inicio ? "O fim precisa ser depois do início." : null;
        setErro(e);
        return !e;
      }}
      enviar={async (chave) => {
        await criarOcorrencia(v.id, {
          tipo_id: tipo,
          inicio,
          fim,
          observacao: obs.trim() || null,
          ferias: ferias ? { aquisitivo_inicio: aqIni, aquisitivo_fim: aqFim, dias, abono_pecuniario: abono } : null,
        }, chave);
        return ferias ? "Férias registradas." : "Afastamento registrado.";
      }}
    >
      {!ferias && (
        <div className="flex flex-col gap-1.5">
          <span className="text-sm font-medium text-texto-suave">Tipo</span>
          <Seletor rotulo="Tipo de afastamento" opcoes={tipos.map((t) => ({ valor: t.id, rotulo: t.nome }))} valor={tipo} aoMudar={setTipo} />
        </div>
      )}
      <div className="grid gap-4 sm:grid-cols-2">
        <CampoData rotulo={ferias ? "Início do gozo" : "Início"} valor={inicio} aoMudar={setInicio} />
        <CampoData rotulo={ferias ? "Fim do gozo" : "Retorno previsto (opcional)"} valor={fim} aoMudar={setFim} />
      </div>
      {ferias && (
        <>
          {dias != null && dias > 0 && <p className="text-sm text-texto-suave">{dias} dias corridos.</p>}
          <div className="grid gap-4 sm:grid-cols-2">
            <CampoData rotulo="Aquisitivo: início" valor={aqIni} aoMudar={setAqIni} />
            <CampoData rotulo="Aquisitivo: fim" valor={aqFim} aoMudar={setAqFim} />
          </div>
          <div className="flex items-center justify-between gap-3">
            <span aria-hidden>Abono pecuniário</span>
            <Interruptor rotulo="Abono pecuniário" ligado={abono} aoMudar={setAbono} />
          </div>
        </>
      )}
      <Campo rotulo="Observação (opcional)" autoComplete="off" value={obs} onChange={(e) => setObs(e.target.value)} />
      {erro && <Aviso tom="perigo">{erro}</Aviso>}
    </FormDialogo>
  );
}
