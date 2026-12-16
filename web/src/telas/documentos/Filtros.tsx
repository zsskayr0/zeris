// A tela de filtros do explorador: grupos de opções lado a lado, aplicados na hora.
import { useQuery } from "@tanstack/react-query";
import { type FiltrosAcervo, ROTULO_ORIGEM } from "@/api/documentos";
import { consultaCategorias } from "@/api/ficha";
import { Botao } from "@/componentes/ui/botao";
import { Dialogo } from "@/componentes/ui/dialogo";
import { cn } from "@/lib/utils";

export type CampoFiltro = "categoria_id" | "validade" | "origem" | "situacao" | "estado";
export type Grupo = { campo: CampoFiltro; titulo: string; opcoes: { valor: string; rotulo: string }[] };

export function useGruposDeFiltro(): Grupo[] {
  const { data: categorias = [] } = useQuery(consultaCategorias);
  return [
    { campo: "categoria_id", titulo: "Categoria", opcoes: categorias.map((c) => ({ valor: c.id, rotulo: c.nome })) },
    {
      campo: "validade",
      titulo: "Validade",
      opcoes: [
        { valor: "vencido", rotulo: "Vencido" },
        { valor: "a_vencer", rotulo: "A vencer" },
        { valor: "valido", rotulo: "Válido" },
        { valor: "sem_validade", rotulo: "Sem validade" },
      ],
    },
    { campo: "origem", titulo: "Origem", opcoes: Object.entries(ROTULO_ORIGEM).map(([valor, rotulo]) => ({ valor, rotulo })) },
    {
      campo: "situacao",
      titulo: "Funcionário",
      opcoes: [
        { valor: "ativo", rotulo: "Ativo" },
        { valor: "desligado", rotulo: "Desligado" },
      ],
    },
    {
      campo: "estado",
      titulo: "Estado",
      opcoes: [
        { valor: "lixeira", rotulo: "Lixeira" },
        { valor: "fora_de_escopo", rotulo: "Fora de escopo" },
      ],
    },
  ];
}

export function TelaFiltros({
  aberto,
  grupos,
  filtros,
  aoMudar,
  aoLimpar,
  aoFechar,
}: {
  aberto: boolean;
  grupos: Grupo[];
  filtros: FiltrosAcervo;
  aoMudar: (campo: CampoFiltro, valor: string | undefined) => void;
  aoLimpar: () => void;
  aoFechar: () => void;
}) {
  return (
    <Dialogo aberto={aberto} aoFechar={aoFechar} titulo="Filtros" className="max-w-3xl">
      <div className="grid gap-x-8 gap-y-5 sm:grid-cols-2">
        {grupos.map((g) => (
          <fieldset key={g.campo} className={cn("flex flex-col gap-2", g.campo === "categoria_id" && "sm:col-span-2")}>
            <legend className="mb-2 text-xs font-semibold tracking-wide text-texto-fraco uppercase">{g.titulo}</legend>
            <div className="flex flex-wrap gap-2">
              {g.opcoes.map((o) => {
                const ligado = filtros[g.campo] === o.valor;
                return (
                  <button
                    key={o.valor}
                    type="button"
                    aria-pressed={ligado}
                    onClick={() => aoMudar(g.campo, ligado ? undefined : o.valor)}
                    className={cn(
                      "h-9 rounded-lg border px-3 text-sm font-medium transition-colors",
                      ligado ? "border-primaria bg-primaria-fundo text-primaria" : "border-texto/12 text-texto-suave hover:bg-texto/6 hover:text-texto",
                    )}
                  >
                    {o.rotulo}
                  </button>
                );
              })}
            </div>
          </fieldset>
        ))}
      </div>
      <div className="flex justify-end gap-2">
        <Botao variante="fantasma" onClick={aoLimpar}>
          Limpar
        </Botao>
        <Botao onClick={aoFechar}>Pronto</Botao>
      </div>
    </Dialogo>
  );
}
