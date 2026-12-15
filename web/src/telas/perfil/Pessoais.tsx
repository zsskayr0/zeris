// Aba "Dados pessoais" (F1, fatia 1b, spec §5.2): identificação, formação, dados sensíveis, endereço, contato e emergência.
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { Phone, ShieldAlert } from "lucide-react";
import { useDeferredValue, useRef, useState } from "react";
import {
  alterarCampoFicha,
  buscarCep,
  type CampoFicha,
  consultaMunicipios,
  criarContato,
  type DadosSensiveis,
  excluirContato,
  type PerfilCompleto,
  opcoesDe,
  PAISES,
  revelarFicha,
  ROTULO_CNH,
  ROTULO_COR_RACA,
  ROTULO_ESCOLARIDADE,
  ROTULO_ESTADO_CIVIL,
  ROTULO_GENERO,
  ROTULO_UF,
} from "@/api/ficha";
import { eErroApi } from "@/api/cliente";
import { alterarCampo, chavesPessoas, revelar } from "@/api/pessoas";
import { Calculado, CampoSimples, Linha, valorDoTexto } from "@/componentes/pessoas/edicao";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { Dialogo } from "@/componentes/ui/dialogo";
import { cpfValido, mascararCpf } from "@/lib/cpf";
import { formatarData, hoje, idade } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";
import { Bloco, BotaoAdicionar, Excluir, Revelar, SemAcesso, Vazio } from "./comum";

const OPCOES_UF = opcoesDe(ROTULO_UF).map((o) => ({ ...o, rotulo: `${o.valor} · ${o.rotulo}` }));
const OPCOES_PAIS = PAISES.map((p) => ({ valor: p, rotulo: p }));
const OPCOES_ESCOLARIDADE = opcoesDe(ROTULO_ESCOLARIDADE);

/**
 * Nacionalidade: sem valor próprio, é a do país de nascimento (mostrada em cinza, "automático"). Só se grava um país
 * quando difere (naturalizado, brasileiro nascido fora). Texto antigo equivalente ("Brasileira" com país Brasil) conta
 * como automático; outro texto antigo aparece como opção até ser trocado.
 */
export function nacionalidadeDerivada(gravada: string | null, pais: string | null) {
  const igualAoPais = gravada != null && pais === "Brasil" && /^brasileir[oa]$/i.test(gravada.trim());
  const valor = gravada == null || igualAoPais ? null : gravada;
  // O próprio país de nascimento não se repete: escolhê-lo é o mesmo que o automático.
  const paises = OPCOES_PAIS.filter((o) => o.valor !== pais || o.valor === valor);
  const opcoes = [...(valor && !PAISES.includes(valor as (typeof PAISES)[number]) ? [{ valor, rotulo: valor }] : []), ...paises];
  return { valor, opcoes, rotuloVazio: pais ? `${pais} · automático` : "Não informado" };
}

/**
 * Cidade de nascimento: no Brasil, um município da UF pela busca do servidor (código do IBGE). O texto antigo
 * (`nascimento_cidade`) sem município ligado aparece "a revisar" até a escolha. Fora do Brasil, continua texto livre.
 */
function CidadeNascimento({ p, podeEditar }: { p: PerfilCompleto; podeEditar: boolean }) {
  const id = p.identificacao;
  const uf = id.nascimento_uf ?? null;
  const m = id.nascimento_municipio ?? null;
  const [termo, setTermo] = useState("");
  const adiado = useDeferredValue(termo);
  const busca = useQuery({ ...consultaMunicipios(uf ?? "", adiado), enabled: !!uf && podeEditar, placeholderData: keepPreviousData });
  if (id.nascimento_pais && id.nascimento_pais !== "Brasil")
    return <CampoSimples pessoa={p} campo="nascimento_cidade" rotulo="Cidade de nascimento" podeEditar={podeEditar} valor={id.nascimento_cidade ?? null} />;
  if (!uf)
    return (
      <Linha rotulo="Cidade de nascimento">
        <span className="text-texto-fraco">{id.nascimento_cidade ? `${id.nascimento_cidade} · a revisar` : "Informe a UF"}</span>
      </Linha>
    );
  const legado = !m && id.nascimento_cidade ? `${id.nascimento_cidade} · a revisar` : undefined;
  return (
    <CampoSimples
      pessoa={p}
      campo="nascimento_municipio_ibge"
      rotulo="Cidade de nascimento"
      podeEditar={podeEditar}
      tipo="lista"
      valor={m?.codigo_ibge ?? null}
      opcoes={(busca.data ?? []).map((x) => ({ valor: x.codigo_ibge, rotulo: x.nome }))}
      rotuloAtual={m?.nome}
      rotuloVazio={legado}
      formatar={() => m?.nome ?? ""}
      aoBuscar={setTermo}
    />
  );
}

type CampoCep = "logradouro" | "bairro" | "cidade" | "uf";
const ROTULO_CEP: Record<CampoCep, string> = { logradouro: "Logradouro", bairro: "Bairro", cidade: "Cidade", uf: "UF" };

/**
 * Ao gravar um CEP de 8 dígitos: busca o endereço no servidor e preenche logradouro, bairro, cidade e UF vazios. Trocar
 * um valor já preenchido pede confirmação. Depois, o foco vai para "Número". Erro do CEP: aviso discreto, nada bloqueia.
 */
function usePreencherPeloCep(p: PerfilCompleto) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [aviso, setAviso] = useState<string | null>(null);
  const [troca, setTroca] = useState<{ campos: Array<[CampoCep, string, string]>; versao: number } | null>(null);
  const bloco = useRef<HTMLDivElement>(null);

  async function gravar(campos: Array<[CampoCep, string]>, versao: number) {
    let v = versao;
    for (const [campo, valor] of campos) v = (await alterarCampoFicha(p.id, campo as CampoFicha, valor, v)).versao;
    await qc.invalidateQueries({ queryKey: chavesPessoas.perfil(p.id) });
    return v;
  }
  function irParaNumero() {
    requestAnimationFrame(() => bloco.current?.querySelector<HTMLButtonElement>('button[aria-label^="Número:"]')?.click());
  }

  async function aoGravarCep(cep: string | null, versao: number) {
    setAviso(null);
    const digitos = (cep ?? "").replace(/\D/g, "");
    if (digitos.length !== 8) return;
    try {
      const r = await buscarCep(digitos);
      const e = p.endereco_estruturado;
      const novos: Array<[CampoCep, string | null | undefined]> = [
        ["logradouro", r.logradouro],
        ["bairro", r.bairro],
        ["cidade", r.cidade],
        ["uf", r.uf],
      ];
      const vazios = novos.filter(([c, n]) => n && !e[c]) as Array<[CampoCep, string]>;
      const diferentes = novos.filter(([c, n]) => n && e[c] && e[c] !== n).map(([c, n]) => [c, e[c]!, n!] as [CampoCep, string, string]);
      const v = vazios.length ? await gravar(vazios, versao) : versao;
      if (vazios.length) avisar("Endereço preenchido pelo CEP.", "sucesso");
      if (diferentes.length) setTroca({ campos: diferentes, versao: v });
      else irParaNumero();
    } catch (x) {
      setAviso(eErroApi(x) ? (mensagemDeErro(x) ?? null) : "Não foi possível buscar o CEP.");
    }
  }

  const dialogo = (
    <Dialogo aberto={!!troca} aoFechar={() => setTroca(null)} titulo="Trocar pelo endereço do CEP?" className="md:w-md">
      {troca && (
        <div className="flex flex-col gap-4">
          <ul className="flex flex-col gap-1.5 text-sm">
            {troca.campos.map(([c, atual, novo]) => (
              <li key={c}>
                <span className="text-texto-suave">{ROTULO_CEP[c]}:</span> {atual} → <strong className="font-semibold">{novo}</strong>
              </li>
            ))}
          </ul>
          <div className="flex justify-end gap-2">
            <Botao
              variante="fantasma"
              onClick={() => {
                setTroca(null);
                irParaNumero();
              }}
            >
              Manter
            </Botao>
            <Botao
              onClick={() => {
                const t = troca;
                setTroca(null);
                void gravar(
                  t.campos.map(([c, , n]) => [c, n]),
                  t.versao,
                )
                  .then(() => {
                    avisar("Endereço trocado pelo do CEP.", "sucesso");
                    irParaNumero();
                  })
                  .catch((x: unknown) => avisar(mensagemDeErro(x) ?? "Não foi possível trocar o endereço.", "perigo"));
              }}
            >
              Trocar
            </Botao>
          </div>
        </div>
      )}
    </Dialogo>
  );
  return { aoGravarCep, aviso, dialogo, bloco };
}

export const formatarCep = (c: string) => (c.length === 8 ? `${c.slice(0, 5)}-${c.slice(5)}` : c);

/** O CPF não se edita na linha (é revelado à parte): digita-se o novo; vazio apaga. */
function CorrigirCpf({ p, aoSalvar }: { p: PerfilCompleto; aoSalvar: () => void }) {
  const tem = !!p.cpf_mascarado;
  const rotulo = tem ? "Corrigir" : "Adicionar";
  const [aberto, setAberto] = useState(false);
  return (
    <>
      <Botao variante="fantasma" tamanho="pequeno" className="ml-2" aria-label={`${rotulo} CPF`} onClick={() => setAberto(true)}>
        {rotulo}
      </Botao>
      <Dialogo aberto={aberto} aoFechar={() => setAberto(false)} titulo="CPF" descricao={p.nome} className="md:w-md">
        {aberto && <FormCpf p={p} aoFechar={() => setAberto(false)} aoSalvar={aoSalvar} />}
      </Dialogo>
    </>
  );
}

function FormCpf({ p, aoFechar, aoSalvar }: { p: PerfilCompleto; aoFechar: () => void; aoSalvar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [texto, setTexto] = useState("");
  const [erro, setErro] = useState<string | undefined>(undefined);
  const [salvando, setSalvando] = useState(false);

  async function salvar() {
    const digitos = texto.replace(/\D/g, "");
    if (texto.trim() && !cpfValido(digitos)) return setErro("CPF inválido. Confira os dígitos.");
    setSalvando(true);
    setErro(undefined);
    try {
      await alterarCampo(p.id, "cpf", digitos || null, p.versao);
      aoSalvar();
      avisar("CPF salvo.");
      aoFechar();
    } catch (x) {
      // A mensagem do servidor fala em readmissão, que não cabe numa correção.
      setErro(eErroApi(x, 409, "cpf_em_uso") ? "CPF já cadastrado em outra pessoa." : (mensagemDeErro(x) ?? "Não foi possível salvar."));
    } finally {
      setSalvando(false);
      void qc.invalidateQueries({ queryKey: chavesPessoas.perfil(p.id) });
      void qc.invalidateQueries({ queryKey: ["pessoas", "lista"] });
    }
  }

  return (
    <form
      noValidate
      className="flex flex-col gap-4"
      onSubmit={(e) => {
        e.preventDefault();
        void salvar();
      }}
    >
      <Campo rotulo="CPF novo" inputMode="numeric" autoComplete="off" data-autofocus value={texto} erro={erro} onChange={(e) => setTexto(mascararCpf(e.target.value))} />
      {p.cpf_mascarado && !texto && <p className="text-sm text-aviso">Vazio apaga o CPF.</p>}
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

export function Pessoais({ p, podeEditar }: { p: PerfilCompleto; podeEditar: boolean }) {
  const hj = hoje();
  const pessoal = p.visivel.pessoal;
  const [cpf, setCpf] = useState<string | null>(null);
  const id = p.identificacao;
  const e = p.endereco_estruturado;
  const cep = usePreencherPeloCep(p);
  // Atalho: campo da ficha com o valor já em texto. Sem acesso à classe pessoal, só a linha "Sem acesso".
  const f = (campo: Parameters<typeof CampoSimples>[0]["campo"], rotulo: string, valor: string | null, extra: Partial<Parameters<typeof CampoSimples>[0]> = {}, ehPessoal = true) =>
    ehPessoal && !pessoal ? (
      <SemAcesso key={campo} rotulo={rotulo} />
    ) : (
      <CampoSimples key={campo} pessoa={p} campo={campo} rotulo={rotulo} podeEditar={podeEditar} valor={valor} {...extra} />
    );
  const topo = (campo: "nome" | "nome_social" | "apelido" | "nascimento" | "telefone" | "email" | "endereco" | "rg" | "observacao", rotulo: string, extra: Partial<Parameters<typeof CampoSimples>[0]> = {}, ehPessoal = true) =>
    ehPessoal && !pessoal ? <SemAcesso key={campo} rotulo={rotulo} /> : <CampoSimples key={campo} pessoa={p} campo={campo} rotulo={rotulo} podeEditar={podeEditar} {...extra} />;

  return (
    <div className="grid gap-4 lg:grid-cols-2">
      <Bloco titulo="Identificação">
        {topo("nome", "Nome completo", {}, false)}
        {topo("nome_social", "Nome social", {}, false)}
        {topo("apelido", "Apelido", {}, false)}
        {topo("nascimento", "Nascimento", { tipo: "data", formatar: (d) => formatarData(d) })}
        {pessoal && p.nascimento && (
          <Calculado rotulo="Idade" valor={`${idade(p.nascimento, hj)} anos`} explicacao={`Calculada pela data de nascimento (${formatarData(p.nascimento)}).`} />
        )}
        {f("genero", "Gênero", id.genero ?? null, { tipo: "lista", opcoes: opcoesDe(ROTULO_GENERO) })}
        {f("estado_civil", "Estado civil", id.estado_civil ?? null, { tipo: "lista", opcoes: opcoesDe(ROTULO_ESTADO_CIVIL) })}
        {f("nome_mae", "Nome da mãe", id.nome_mae ?? null)}
        {f("nome_pai", "Nome do pai", id.nome_pai ?? null)}
      </Bloco>

      <Bloco titulo="Naturalidade e documentos">
        {f("nascimento_pais", "País de nascimento", id.nascimento_pais ?? null, { tipo: "lista", opcoes: OPCOES_PAIS })}
        {(() => {
          const n = nacionalidadeDerivada(id.nacionalidade ?? null, pessoal ? (id.nascimento_pais ?? null) : null);
          return f("nacionalidade", "Nacionalidade", n.valor, { tipo: "lista", opcoes: n.opcoes, rotuloVazio: n.rotuloVazio }, false);
        })()}
        {f("nascimento_uf", "UF de nascimento", id.nascimento_uf ?? null, { tipo: "lista", opcoes: OPCOES_UF })}
        {pessoal ? <CidadeNascimento p={p} podeEditar={podeEditar} /> : <SemAcesso rotulo="Cidade de nascimento" />}
        {!pessoal ? (
          <SemAcesso rotulo="CPF" />
        ) : (
          <Linha rotulo="CPF">
            {cpf ? (
              <span className="font-mono tabular-nums">{cpf}</span>
            ) : p.cpf_mascarado ? (
              <span className="flex flex-wrap items-center gap-2">
                <span className="font-mono text-texto-suave tabular-nums">{p.cpf_mascarado}</span>
                <Revelar rotulo="Revelar" pedir={() => revelar(p.id, "cpf")} aoRevelar={(r) => setCpf(r.cpf ? mascararCpf(r.cpf) : "—")} />
              </span>
            ) : (
              <span className="text-texto-fraco">—</span>
            )}
            {podeEditar && <CorrigirCpf p={p} aoSalvar={() => setCpf(null)} />}
          </Linha>
        )}
        {topo("rg", "RG")}
        {f("rg_orgao", "Órgão emissor", id.rg_orgao ?? null)}
        {f("rg_uf", "UF do RG", id.rg_uf ?? null, { tipo: "lista", opcoes: OPCOES_UF })}
        {f("cnh_numero", "CNH", id.cnh_numero ?? null, { inputMode: "numeric", formatar: (v) => <span className="font-mono tabular-nums">{v}</span> })}
        {f("cnh_categoria", "Categoria da CNH", id.cnh_categoria ?? null, { tipo: "lista", opcoes: opcoesDe(ROTULO_CNH) })}
      </Bloco>

      <Bloco titulo="Formação">
        {f("escolaridade", "Escolaridade", p.formacao.escolaridade ?? null, { tipo: "lista", opcoes: OPCOES_ESCOLARIDADE }, false)}
        {f("formacao_conclusao", "Conclusão", p.formacao.formacao_conclusao ?? null, { tipo: "data", formatar: (d) => formatarData(d) }, false)}
        {f(
          "formacao_areas",
          "Áreas de formação",
          p.formacao.formacao_areas.length ? p.formacao.formacao_areas.join(", ") : null,
          {
            vazio: "Adicionar (separe por vírgula)",
            // O servidor guarda uma lista; aqui se digita separado por vírgula.
            salvar: (v, versao) => alterarCampoFicha(p.id, "formacao_areas", v ? v.split(",").map((a) => a.trim()).filter(Boolean) : null, versao),
            formatar: (v) => (
              <span className="flex flex-wrap gap-1.5">
                {v.split(",").map((a) => (
                  <span key={a} className="rounded-full bg-texto/6 px-2.5 py-0.5 text-sm">
                    {a.trim()}
                  </span>
                ))}
              </span>
            ),
          },
          false,
        )}
      </Bloco>

      <Sensiveis p={p} podeEditar={podeEditar} />

      <Bloco titulo="Endereço">
        <div ref={cep.bloco} className="contents">
        {f("cep", "CEP", e.cep ?? null, {
          inputMode: "numeric",
          formatar: (c) => <span className="font-mono tabular-nums">{formatarCep(c)}</span>,
          aoGravar: (v, versao) => void cep.aoGravarCep(v, versao),
        })}
        {cep.aviso && (
          <p role="status" className="-mt-1 pb-1 text-sm text-aviso">
            {cep.aviso}
          </p>
        )}
        {f("logradouro", "Logradouro", e.logradouro ?? null)}
        {f("endereco_numero", "Número", e.endereco_numero ?? null)}
        {f("complemento", "Complemento", e.complemento ?? null)}
        {f("bairro", "Bairro", e.bairro ?? null)}
        {f("cidade", "Cidade", e.cidade ?? null)}
        {f("uf", "UF", e.uf ?? null, { tipo: "lista", opcoes: OPCOES_UF })}
        </div>
        {pessoal && p.endereco && topo("endereco", "Endereço (texto antigo)")}
        {cep.dialogo}
      </Bloco>

      <Bloco titulo="Contato">
        {topo("telefone", "Telefone principal", { tipo: "telefone" }, false)}
        {f("whatsapp_mesmo_telefone", "WhatsApp é o mesmo", p.contato.whatsapp_mesmo_telefone == null ? null : String(p.contato.whatsapp_mesmo_telefone), { tipo: "simnao" })}
        {pessoal && p.contato.whatsapp_mesmo_telefone !== true && f("whatsapp", "WhatsApp", p.contato.whatsapp ?? null, { tipo: "telefone" })}
        {f("telefone_alternativo", "Telefone alternativo", p.contato.telefone_alternativo ?? null, { tipo: "telefone" })}
        {topo("email", "E-mail", { tipo: "email" })}
      </Bloco>

      <ContatosEmergencia p={p} podeEditar={podeEditar} />

      <Bloco titulo="Observação" className="lg:col-span-2">
        {topo("observacao", "Observação", { vazio: "Adicionar uma observação" })}
      </Bloco>
    </div>
  );
}

/** Cor/raça e deficiência: dado sensível (LGPD art. 5º, II). Só aparece pelo "revelar", que registra o acesso. */
function Sensiveis({ p, podeEditar }: { p: PerfilCompleto; podeEditar: boolean }) {
  const [revelado, setRevelado] = useState<DadosSensiveis | null>(null);
  const s = p.sensivel;
  const campo = (c: keyof DadosSensiveis, rotulo: string, extra: Partial<Parameters<typeof CampoSimples>[0]> = {}) => {
    const bruto = revelado?.[c];
    const valor = bruto == null ? null : String(bruto);
    return (
      <CampoSimples
        key={c}
        pessoa={p}
        campo={c}
        rotulo={rotulo}
        podeEditar={podeEditar}
        valor={valor}
        // Gravou: o valor revelado passa a ser o novo (o servidor não o devolve no perfil).
        salvar={async (v, versao) => {
          const valor = valorDoTexto(extra.tipo ?? "texto", v);
          const r = await alterarCampoFicha(p.id, c, valor, versao);
          setRevelado((x) => (x ? { ...x, [c]: valor } : x));
          return r;
        }}
        versao={p.versao}
        {...extra}
      />
    );
  };
  return (
    <Bloco titulo="Dados sensíveis">
      <p className="flex gap-2 py-2 text-sm text-texto-suave">
        <ShieldAlert aria-hidden className="mt-0.5 size-4 shrink-0 text-aviso" />
        Ao revelar, o acesso fica registrado.
      </p>
      {!s ? (
        <Vazio>Seu acesso não inclui os dados sensíveis.</Vazio>
      ) : revelado ? (
        <>
          {campo("cor_raca", "Cor/raça", { tipo: "lista", opcoes: opcoesDe(ROTULO_COR_RACA) })}
          {campo("pcd", "Pessoa com deficiência", { tipo: "simnao" })}
          {revelado.pcd && campo("pcd_tipo", "Tipo de deficiência")}
          {revelado.pcd && campo("pcd_observacao", "Observação", { vazio: "Adaptações, cuidados" })}
        </>
      ) : (
        <>
          <Linha rotulo="Cor/raça">
            <span className="text-texto-suave">{s.cor_raca ? "Informada" : "Não informada"}</span>
          </Linha>
          <Linha rotulo="Deficiência">
            <span className="text-texto-suave">{s.deficiencia ? "Informada" : "Não informada"}</span>
          </Linha>
          <div className="py-2">
            <Revelar rotulo="Revelar dados sensíveis" pedir={() => revelarFicha(p.id, "sensivel")} aoRevelar={(r) => setRevelado(r.sensivel ?? {})} />
          </div>
        </>
      )}
    </Bloco>
  );
}

function ContatosEmergencia({ p, podeEditar }: { p: PerfilCompleto; podeEditar: boolean }) {
  const [novo, setNovo] = useState(false);
  if (!p.visivel.pessoal)
    return (
      <Bloco titulo="Contatos de emergência">
        <Vazio>Seu acesso não inclui os contatos de emergência.</Vazio>
      </Bloco>
    );
  return (
    <Bloco titulo="Contatos de emergência" acao={podeEditar && <BotaoAdicionar onClick={() => setNovo(true)}>Adicionar</BotaoAdicionar>}>
      {p.contatos_emergencia.length === 0 ? (
        <Vazio>Nenhum contato de emergência.</Vazio>
      ) : (
        <ul className="flex flex-col">
          {p.contatos_emergencia.map((c) => (
            <li key={c.id} className="flex min-h-12 items-center gap-3 py-1.5">
              <span className="flex min-w-0 flex-1 flex-col">
                <span className="truncate font-medium">{c.nome}</span>
                <span className="text-sm text-texto-suave">{c.relacao ?? "—"}</span>
              </span>
              <a
                href={`tel:${c.celular.replace(/\D/g, "")}`}
                className="flex h-9 items-center gap-1.5 rounded-lg px-2.5 font-mono text-sm tabular-nums transition-colors hover:bg-texto/6"
                aria-label={`Ligar para ${c.nome}: ${c.celular}`}
              >
                <Phone aria-hidden className="size-4 text-primaria" />
                {c.celular}
              </a>
              {podeEditar && (
                <Excluir
                  rotulo={`Excluir contato ${c.nome}`}
                  titulo="Excluir contato de emergência"
                  descricao={
                    <>
                      <strong className="text-texto">{c.nome}</strong> deixa de ser contato de emergência de {p.nome}.
                    </>
                  }
                  pessoaId={p.id}
                  excluir={() => excluirContato(c.id)}
                  sucesso="Contato excluído."
                />
              )}
            </li>
          ))}
        </ul>
      )}
      <NovoContato aberto={novo} aoFechar={() => setNovo(false)} pessoaId={p.id} />
    </Bloco>
  );
}

function NovoContato({ aberto, aoFechar, pessoaId }: { aberto: boolean; aoFechar: () => void; pessoaId: string }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [nome, setNome] = useState("");
  const [relacao, setRelacao] = useState("");
  const [celular, setCelular] = useState("");
  const [erros, setErros] = useState<{ nome?: string; celular?: string; geral?: string }>({});
  const [salvando, setSalvando] = useState(false);
  const [chave, setChave] = useState(() => crypto.randomUUID());
  async function enviar() {
    const e: typeof erros = {};
    if (!nome.trim()) e.nome = "Informe o nome.";
    if (celular.replace(/\D/g, "").length < 10) e.celular = "Informe o celular com DDD.";
    setErros(e);
    if (Object.keys(e).length) return;
    setSalvando(true);
    try {
      await criarContato(pessoaId, { nome: nome.trim(), relacao: relacao.trim() || null, celular: celular.trim() }, chave);
      setChave(crypto.randomUUID());
      void qc.invalidateQueries({ queryKey: chavesPessoas.perfil(pessoaId) });
      setNome("");
      setRelacao("");
      setCelular("");
      aoFechar();
      avisar("Contato adicionado.");
    } catch (err) {
      setErros({ geral: mensagemDeErro(err) ?? undefined });
    } finally {
      setSalvando(false);
    }
  }
  return (
    <Dialogo aberto={aberto} aoFechar={aoFechar} titulo="Novo contato de emergência" className="md:w-md">
      <form
        noValidate
        onSubmit={(ev) => {
          ev.preventDefault();
          void enviar();
        }}
        className="flex flex-col gap-4"
      >
        <Campo rotulo="Nome" autoComplete="off" data-autofocus value={nome} erro={erros.nome} onChange={(ev) => setNome(ev.target.value)} />
        <Campo rotulo="Relação (opcional)" placeholder="Mãe, irmão, vizinha…" autoComplete="off" value={relacao} onChange={(ev) => setRelacao(ev.target.value)} />
        <Campo rotulo="Celular" inputMode="tel" autoComplete="off" value={celular} erro={erros.celular} onChange={(ev) => setCelular(ev.target.value)} />
        {erros.geral && <Aviso tom="perigo">{erros.geral}</Aviso>}
        <div className="flex justify-end gap-2">
          <Botao variante="fantasma" onClick={aoFechar}>
            Cancelar
          </Botao>
          <Botao type="submit" carregando={salvando}>
            Adicionar
          </Botao>
        </div>
      </form>
    </Dialogo>
  );
}
