// Configurações › Instituição: departamentos e sindicatos, as listas que a ficha usa no vínculo (F1, fatia 1b).
// Sem vigência no cadastro: nome, ativo, CNPJ do sindicato; o departamento tem responsável e ordem (D35), que é a
// ordem das colunas do quadro. Desativado some das escolhas novas; quem já
// está nele continua. Qualquer papel lê; só a Direção grava (o servidor recusa com 403 e a tela mostra a recusa).
import { type QueryKey, useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowDown, ArrowUp, ArrowUpDown, Building2, ChevronRight, Landmark, type LucideIcon, Plus } from "lucide-react";
import { useState } from "react";
import { eErroApi } from "@/api/cliente";
import {
  alterarDepartamento,
  alterarSindicato,
  chavesFicha,
  consultaDepartamentos,
  consultaSindicatos,
  criarDepartamento,
  criarSindicato,
} from "@/api/ficha";
import { chavesPessoas, consultaPessoas } from "@/api/pessoas";
import { chavesQuadro } from "@/api/quadro";
import { Cabecalho } from "@/componentes/config/pecas";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Campo } from "@/componentes/ui/campo";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Interruptor } from "@/componentes/ui/interruptor";
import { type Filtro, ItemLista, Lista } from "@/componentes/ui/lista";
import { Seletor } from "@/componentes/ui/seletor";
import { mensagemDeErro } from "@/lib/erros";
import { ErroLista, Grupo, Situacao } from "@/telas/Cadastros";

/** O que os dois cadastros têm em comum (DepartamentoVista e SindicatoVista). */
type Item = {
  id: string;
  nome: string;
  ativo: boolean;
  em_uso: number;
  cnpj?: string | null;
  ordem?: number | null;
  responsavel_pessoa_id?: string | null;
  responsavel_nome?: string | null;
};
/** `responsavel`: id da pessoa, `null` para tirar; ausente = mantém. */
type Dados = { nome: string; cnpj?: string | null; ativo?: boolean; responsavel?: string | null };

type Config = {
  titulo: string;
  grupo: string;
  singular: string;
  novo: string;
  Icone: LucideIcon;
  chave: QueryKey;
  comCnpj: boolean;
  /** Departamento: responsável (pessoa) e ordem. */
  comResponsavel: boolean;
  existente: string;
  criar: (d: { nome: string; cnpj?: string | null; responsavel?: string | null }) => Promise<unknown>;
  alterar: (id: string, d: Dados) => Promise<unknown>;
};

const FILTROS: Filtro<Item>[] = [
  { id: "ativos", rotulo: "Ativos", aceita: (i) => i.ativo },
  { id: "desativados", rotulo: "Desativados", aceita: (i) => !i.ativo },
];

/** "12.345.678/0001-90" a partir dos dígitos, à medida que se digita. */
export function mascararCnpj(t: string): string {
  const d = t.replace(/\D/g, "").slice(0, 14);
  const partes: Array<[number, number, string]> = [
    [0, 2, ""],
    [2, 5, "."],
    [5, 8, "."],
    [8, 12, "/"],
    [12, 14, "-"],
  ];
  return partes.map(([i, f, sep]) => (d.length > i ? (i ? sep : "") + d.slice(i, f) : "")).join("");
}

/** Vazio ou 14 dígitos, como o servidor aceita. Devolve os dígitos, `null` (vazio) ou `undefined` (inválido). */
function lerCnpj(t: string): string | null | undefined {
  const d = t.replace(/\D/g, "");
  if (!d) return null;
  return d.length === 14 ? d : undefined;
}

const emUso = (n: number) => (n === 0 ? "Nenhum vínculo" : n === 1 ? "1 vínculo" : `${n} vínculos`);

function TelaCadastroSimples({ c, consulta }: { c: Config; consulta: { data?: Item[]; isPending: boolean; isError: boolean; error: unknown } }) {
  const [novo, setNovo] = useState(false);
  const [ordenando, setOrdenando] = useState(false);
  const [aberto, setAberto] = useState<string | null>(null);
  const item = consulta.data?.find((i) => i.id === aberto) ?? null;
  return (
    <div className="flex flex-col gap-6">
      <Cabecalho titulo={c.titulo}>
        {c.comResponsavel && (consulta.data?.filter((i) => i.ativo).length ?? 0) > 1 && (
          <Botao tamanho="pequeno" variante="secundaria" onClick={() => setOrdenando(true)}>
            <ArrowUpDown aria-hidden className="size-3.5" />
            Ordenar
          </Botao>
        )}
        <Botao tamanho="pequeno" onClick={() => setNovo(true)}>
          <Plus aria-hidden className="size-3.5" />
          {c.novo}
        </Botao>
      </Cabecalho>
      {consulta.isError ? (
        <ErroLista erro={consulta.error} />
      ) : (
        <Grupo titulo={c.grupo}>
          <Lista
            rotulo={c.titulo}
            itens={consulta.data}
            carregando={consulta.isPending}
            chave={(i) => i.id}
            textoBusca={(i) => `${i.nome} ${i.cnpj ?? ""}`}
            filtros={FILTROS}
            vazio={<p>Nenhum {c.singular} ainda.</p>}
          >
            {(i) => (
              <button
                type="button"
                onClick={() => setAberto(i.id)}
                aria-label={`Editar ${i.nome}`}
                className="w-full rounded-2xl text-left transition-transform duration-200 ease-mola active:scale-99"
              >
                <ItemLista
                  inicio={
                    <span className="grid size-10 place-items-center rounded-xl bg-primaria-fundo text-primaria">
                      <c.Icone aria-hidden className="size-5" strokeWidth={1.75} />
                    </span>
                  }
                  titulo={i.nome}
                  detalhe={
                    <span className="tabular-nums">
                      {i.cnpj && <span className="font-mono">{mascararCnpj(i.cnpj)} · </span>}
                      {i.responsavel_nome && `Responsável: ${i.responsavel_nome} · `}
                      {emUso(i.em_uso)}
                    </span>
                  }
                  fim={
                    <>
                      <span className="max-sm:hidden">
                        <Situacao ativo={i.ativo} />
                      </span>
                      <ChevronRight aria-hidden className="size-5 shrink-0 text-texto-fraco" />
                    </>
                  }
                />
              </button>
            )}
          </Lista>
        </Grupo>
      )}
      <Dialogo aberto={novo} aoFechar={() => setNovo(false)} titulo={c.novo} className="md:w-lg">
        {novo && <Formulario c={c} aoFechar={() => setNovo(false)} />}
      </Dialogo>
      <Dialogo aberto={ordenando} aoFechar={() => setOrdenando(false)} titulo={`Ordem dos ${c.titulo.toLocaleLowerCase("pt-BR")}`} className="md:w-md">
        {ordenando && consulta.data && <Ordenar itens={consulta.data.filter((i) => i.ativo)} aoFechar={() => setOrdenando(false)} />}
      </Dialogo>
      <Dialogo aberto={item !== null} aoFechar={() => setAberto(null)} titulo={item?.nome ?? ""} descricao={emUso(item?.em_uso ?? 0)} className="md:w-lg">
        {item && <Formulario c={c} item={item} aoFechar={() => setAberto(null)} />}
      </Dialogo>
    </div>
  );
}

/** Ordem dos departamentos ativos (a do quadro): subir e descer, e salvar de uma vez. */
function Ordenar({ itens, aoFechar }: { itens: Item[]; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [lista, setLista] = useState(itens);
  const [erro, setErro] = useState<string | null>(null);
  const [salvando, setSalvando] = useState(false);
  const mover = (i: number, d: -1 | 1) =>
    setLista((l) => {
      const n = [...l];
      [n[i], n[i + d]] = [n[i + d]!, n[i]!];
      return n;
    });
  async function salvar() {
    setSalvando(true);
    setErro(null);
    try {
      // Ordem de 10 em 10; um PATCH por departamento que mudou.
      for (const [i, d] of lista.entries()) if (d.ordem !== (i + 1) * 10) await alterarDepartamento(d.id, { ordem: (i + 1) * 10 });
      void qc.invalidateQueries({ queryKey: chavesFicha.departamentos });
      void qc.invalidateQueries({ queryKey: chavesQuadro.todos });
      aoFechar();
      avisar("Ordem salva.");
    } catch (x) {
      setErro(mensagemDeErro(x));
      void qc.invalidateQueries({ queryKey: chavesFicha.departamentos });
    } finally {
      setSalvando(false);
    }
  }
  return (
    <div className="flex flex-col gap-4">
      <ol aria-label="Ordem" className="flex flex-col gap-1.5">
        {lista.map((d, i) => (
          <li key={d.id} className="flex items-center gap-2 rounded-xl bg-texto/5 py-1.5 pr-1.5 pl-3">
            <span className="w-6 text-sm text-texto-fraco tabular-nums">{i + 1}</span>
            <span className="min-w-0 flex-1 truncate font-medium">{d.nome}</span>
            <Botao variante="fantasma" tamanho="pequeno" aria-label={`Subir ${d.nome}`} disabled={i === 0} onClick={() => mover(i, -1)}>
              <ArrowUp aria-hidden className="size-4" />
            </Botao>
            <Botao variante="fantasma" tamanho="pequeno" aria-label={`Descer ${d.nome}`} disabled={i === lista.length - 1} onClick={() => mover(i, 1)}>
              <ArrowDown aria-hidden className="size-4" />
            </Botao>
          </li>
        ))}
      </ol>
      {erro && <Aviso tom="perigo">{erro}</Aviso>}
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoFechar}>
          Cancelar
        </Botao>
        <Botao carregando={salvando} onClick={() => void salvar()}>
          Salvar ordem
        </Botao>
      </div>
    </div>
  );
}

/** Responsável do departamento: qualquer pessoa ativa, com busca. */
function SeletorResponsavel({ valor, aoMudar, atual }: { valor: string; aoMudar: (v: string) => void; atual?: Item }) {
  const pessoas = useQuery(consultaPessoas({ visao: "equipe_atual" }));
  const opcoes = [
    { valor: "", rotulo: "Sem responsável" },
    ...(pessoas.data ?? []).map((p) => ({ valor: p.id, rotulo: p.nome, descricao: p.matricula != null ? `#${p.matricula}` : undefined })),
  ];
  // Quem já é responsável e não está mais ativa continua aparecendo.
  if (atual?.responsavel_pessoa_id && !opcoes.some((o) => o.valor === atual.responsavel_pessoa_id))
    opcoes.push({ valor: atual.responsavel_pessoa_id, rotulo: atual.responsavel_nome ?? "Responsável atual", descricao: undefined });
  return (
    <div className="flex flex-col gap-1.5">
      <span aria-hidden className="text-sm font-medium text-texto-suave">
        Responsável (opcional)
      </span>
      <Seletor rotulo="Responsável (opcional)" opcoes={opcoes} valor={valor} aoMudar={aoMudar} busca />
    </div>
  );
}

/** Criar (sem `item`) ou editar: nome, CNPJ (sindicato), responsável (departamento) e, na edição, ativo. */
function Formulario({ c, item, aoFechar }: { c: Config; item?: Item; aoFechar: () => void }) {
  const qc = useQueryClient();
  const avisar = useAvisar();
  const [nome, setNome] = useState(item?.nome ?? "");
  const [responsavel, setResponsavel] = useState(item?.responsavel_pessoa_id ?? "");
  const [cnpj, setCnpj] = useState(item?.cnpj ? mascararCnpj(item.cnpj) : "");
  const [erros, setErros] = useState<{ nome?: string; cnpj?: string; geral?: string }>({});
  const [salvando, setSalvando] = useState(false);
  const cnpjLido = lerCnpj(cnpj);
  const Nome = `${c.singular[0]!.toUpperCase()}${c.singular.slice(1)}`;
  const mudouResponsavel = c.comResponsavel && responsavel !== (item?.responsavel_pessoa_id ?? "");
  const mudou = !item || nome.trim() !== item.nome || (c.comCnpj && cnpjLido !== (item.cnpj ?? null)) || mudouResponsavel;

  const recarregar = () => {
    void qc.invalidateQueries({ queryKey: c.chave });
    // O nome aparece no perfil e na tabela de Pessoas.
    void qc.invalidateQueries({ queryKey: chavesPessoas.todas });
    void qc.invalidateQueries({ queryKey: chavesQuadro.todos });
  };

  function falhou(x: unknown) {
    if (eErroApi(x, 409, c.existente)) setErros({ nome: `Já existe um ${c.singular} com este nome.` });
    else setErros({ geral: mensagemDeErro(x) ?? undefined });
  }

  async function enviar() {
    const e: typeof erros = {};
    if (!nome.trim()) e.nome = "Informe o nome.";
    if (c.comCnpj && cnpjLido === undefined) e.cnpj = "O CNPJ tem 14 dígitos. Deixe vazio se não souber.";
    setErros(e);
    if (Object.keys(e).length) return;
    setSalvando(true);
    try {
      const dados = {
        nome: nome.trim(),
        ...(c.comCnpj ? { cnpj: cnpjLido ?? null } : {}),
        ...(mudouResponsavel ? { responsavel: responsavel || null } : {}),
      };
      if (item) {
        // Na edição, CNPJ vazio vai como texto vazio: é assim que o servidor apaga.
        await c.alterar(item.id, c.comCnpj ? { ...dados, cnpj: cnpjLido ?? "" } : dados);
      } else await c.criar(dados);
      recarregar();
      aoFechar();
      avisar(item ? `${Nome} salvo.` : `${Nome} criado.`);
    } catch (x) {
      falhou(x);
    } finally {
      setSalvando(false);
    }
  }

  async function mudarAtivo(ativo: boolean) {
    if (!item) return;
    setErros({});
    try {
      await c.alterar(item.id, { nome: item.nome, ativo });
      recarregar();
      avisar(ativo ? `${Nome} reativado.` : `${Nome} desativado.`);
    } catch (x) {
      falhou(x);
    }
  }

  return (
    <div className="flex flex-col gap-5">
      <form
        noValidate
        onSubmit={(e) => {
          e.preventDefault();
          void enviar();
        }}
        className="flex flex-col gap-4"
      >
        <Campo rotulo="Nome" autoComplete="off" data-autofocus value={nome} erro={erros.nome} onChange={(e) => setNome(e.target.value)} />
        {c.comCnpj && (
          <Campo
            rotulo="CNPJ (opcional)"
            inputMode="numeric"
            autoComplete="off"
            value={cnpj}
            erro={erros.cnpj}
            onChange={(e) => setCnpj(mascararCnpj(e.target.value))}
            className="font-mono"
          />
        )}
        {c.comResponsavel && <SeletorResponsavel valor={responsavel} aoMudar={setResponsavel} atual={item} />}
        {erros.geral && <Aviso tom="perigo">{erros.geral}</Aviso>}
        <div className="flex justify-end gap-2">
          {!item && (
            <Botao variante="fantasma" onClick={aoFechar}>
              Cancelar
            </Botao>
          )}
          <Botao type="submit" variante={item ? "secundaria" : "primaria"} carregando={salvando} disabled={!mudou}>
            {item ? "Salvar" : "Criar"}
          </Botao>
        </div>
      </form>
      {item && (
        <label className="flex items-center justify-between gap-3">
          <span className="flex flex-col">
            <span className="font-medium">Ativo</span>
            <span className="text-sm text-texto-suave">Desativado, some das escolhas novas; quem já está nele continua.</span>
          </span>
          <Interruptor rotulo="Ativo" ligado={item.ativo} aoMudar={(a) => void mudarAtivo(a)} />
        </label>
      )}
    </div>
  );
}

const DEPARTAMENTOS: Config = {
  titulo: "Departamentos",
  grupo: "Departamentos da instituição",
  singular: "departamento",
  novo: "Novo departamento",
  Icone: Building2,
  chave: chavesFicha.departamentos,
  comCnpj: false,
  comResponsavel: true,
  existente: "departamento_existente",
  criar: (d) => criarDepartamento({ nome: d.nome, responsavel_pessoa_id: d.responsavel ?? null }),
  alterar: (id, d) =>
    alterarDepartamento(id, {
      nome: d.nome,
      ...(d.ativo === undefined ? {} : { ativo: d.ativo }),
      // Texto vazio apaga o responsável; ausente mantém.
      ...(d.responsavel === undefined ? {} : { responsavel_pessoa_id: d.responsavel ?? "" }),
    }),
};

const SINDICATOS: Config = {
  titulo: "Sindicatos",
  grupo: "Sindicatos cadastrados",
  singular: "sindicato",
  novo: "Novo sindicato",
  Icone: Landmark,
  chave: chavesFicha.sindicatos,
  comCnpj: true,
  comResponsavel: false,
  existente: "sindicato_existente",
  criar: (d) => criarSindicato({ nome: d.nome, cnpj: d.cnpj ?? null }),
  alterar: (id, d) =>
    alterarSindicato(id, { nome: d.nome, ...(d.cnpj === undefined ? {} : { cnpj: d.cnpj }), ...(d.ativo === undefined ? {} : { ativo: d.ativo }) }),
};

export function TelaDepartamentos() {
  return <TelaCadastroSimples c={DEPARTAMENTOS} consulta={useQuery(consultaDepartamentos)} />;
}

export function TelaSindicatos() {
  return <TelaCadastroSimples c={SINDICATOS} consulta={useQuery(consultaSindicatos)} />;
}
