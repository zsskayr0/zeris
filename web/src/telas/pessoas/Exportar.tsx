// Exportar a lista de Pessoas (ZERIS-FRONTEND §3.1, F1 fatia 4b): CSV ou XLSX das colunas visíveis, com os filtros e a
// "situação em" da tela. Colunas sensíveis vêm desmarcadas, com cadeado; marcá-las registra o acesso no servidor.
import { Download, FileSpreadsheet, FileText, Lock } from "lucide-react";
import { useEffect, useId, useState } from "react";
import { exportarPessoas, type Formato, salvarArquivo } from "@/api/exportacao";
import type { FiltrosPessoas } from "@/api/pessoas";
import { Aviso } from "@/componentes/ui/aviso";
import { useAvisar } from "@/componentes/ui/avisos";
import { Botao } from "@/componentes/ui/botao";
import { Dialogo } from "@/componentes/ui/dialogo";
import { Interruptor } from "@/componentes/ui/interruptor";
import { Segmentos } from "@/componentes/ui/segmentos";
import { formatarData } from "@/lib/datas";
import { mensagemDeErro } from "@/lib/erros";

/**
 * Coluna da tela → coluna da exportação. `sensivel`: classe não-geral (pessoal) no servidor; se ele discordar, recusa
 * com 422 e a mensagem aparece aqui.
 */
const DA_TELA: Record<string, { coluna: string; sensivel?: boolean }> = {
  matricula: { coluna: "matricula" },
  vinculo: { coluna: "vinculo" },
  cargo: { coluna: "cargo" },
  situacao: { coluna: "situacao" },
  equipe: { coluna: "equipe" },
  admissao: { coluna: "inicio" },
  telefone: { coluna: "telefone" },
  nascimento: { coluna: "nascimento", sensivel: true },
  cpf: { coluna: "cpf", sensivel: true },
};

export type ColunaVisivel = { id: string; titulo: string };

export function Exportar({
  aberto,
  aoFechar,
  colunas,
  filtros,
  quantas,
}: {
  aberto: boolean;
  aoFechar: () => void;
  /** Colunas visíveis da tabela, na ordem (o nome vai sempre, logo depois da matrícula). */
  colunas: ColunaVisivel[];
  filtros: FiltrosPessoas;
  quantas: number;
}) {
  const avisar = useAvisar();
  const id = useId();
  const exportaveis = colunas.filter((c) => DA_TELA[c.id]);
  const [formato, setFormato] = useState<Formato>("xlsx");
  const [marcadas, setMarcadas] = useState<string[]>([]);
  const [erro, setErro] = useState<string | null>(null);
  const [baixando, setBaixando] = useState(false);

  // Cada abertura começa com as visíveis marcadas, menos as sensíveis.
  useEffect(() => {
    if (!aberto) return;
    setMarcadas(exportaveis.filter((c) => !DA_TELA[c.id]!.sensivel).map((c) => c.id));
    setErro(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [aberto]);

  const sensiveisMarcadas = exportaveis.filter((c) => DA_TELA[c.id]!.sensivel && marcadas.includes(c.id));

  async function baixar() {
    setBaixando(true);
    setErro(null);
    // O nome entra depois da matrícula (ou primeiro), como na tela.
    const escolhidas = exportaveis.filter((c) => marcadas.includes(c.id)).map((c) => DA_TELA[c.id]!.coluna);
    const i = escolhidas[0] === "matricula" ? 1 : 0;
    const ordem = [...escolhidas.slice(0, i), "nome", ...escolhidas.slice(i)];
    try {
      const { arquivo, nome } = await exportarPessoas({ formato, colunas: ordem, sensiveis: sensiveisMarcadas.length > 0, filtros });
      salvarArquivo(arquivo, nome);
      aoFechar();
      avisar(`Lista exportada: ${nome}.`, "sucesso");
    } catch (e) {
      setErro(mensagemDeErro(e));
    } finally {
      setBaixando(false);
    }
  }

  return (
    <Dialogo
      aberto={aberto}
      aoFechar={aoFechar}
      titulo="Exportar lista"
      descricao={
        <>
          {quantas} {quantas === 1 ? "pessoa" : "pessoas"}, com os filtros da tela
          {filtros.em ? <> · como estava em {formatarData(filtros.em)}</> : null}.
        </>
      }
    >
      <div className="flex flex-col gap-5">
        <Segmentos
          rotulo="Formato"
          opcoes={[
            { valor: "xlsx", rotulo: "Planilha (XLSX)", icone: <FileSpreadsheet aria-hidden className="size-4" /> },
            { valor: "csv", rotulo: "CSV", icone: <FileText aria-hidden className="size-4" /> },
          ]}
          valor={formato}
          aoMudar={setFormato}
          className="w-full"
        />
        <fieldset className="flex flex-col">
          <legend id={id} className="pb-1 text-sm font-medium text-texto-suave">
            Colunas
          </legend>
          <div className="flex h-10 items-center justify-between gap-4 px-1 text-texto-suave">
            <span>Nome</span>
            <span className="text-sm">sempre</span>
          </div>
          {exportaveis.map((c) => {
            const sensivel = DA_TELA[c.id]!.sensivel;
            return (
              <div key={c.id} className="flex min-h-10 items-center justify-between gap-4 px-1">
                <span className="flex flex-col">
                  <span className="flex items-center gap-1.5">
                    {sensivel && <Lock aria-hidden className="size-3.5 text-aviso" />}
                    {c.titulo}
                  </span>
                  {sensivel && <span className="text-xs text-texto-fraco">Dado pessoal: o acesso fica registrado.</span>}
                </span>
                <Interruptor
                  rotulo={sensivel ? `${c.titulo} (dado pessoal)` : c.titulo}
                  ligado={marcadas.includes(c.id)}
                  aoMudar={(l) => setMarcadas((m) => (l ? [...m, c.id] : m.filter((x) => x !== c.id)))}
                />
              </div>
            );
          })}
        </fieldset>
        {sensiveisMarcadas.length > 0 && (
          <Aviso tom="aviso">
            {sensiveisMarcadas.map((c) => c.titulo).join(" e ")} {sensiveisMarcadas.length === 1 ? "é dado pessoal" : "são dados pessoais"}: o acesso
            fica registrado (quem, quando, quantas linhas e quais colunas).
          </Aviso>
        )}
        {erro && <Aviso tom="perigo">{erro}</Aviso>}
        <div className="flex justify-end gap-2">
          <Botao variante="fantasma" onClick={aoFechar}>
            Cancelar
          </Botao>
          <Botao onClick={() => void baixar()} carregando={baixando} disabled={quantas === 0}>
            <Download aria-hidden className="size-4" />
            Baixar {formato.toUpperCase()}
          </Botao>
        </div>
      </div>
    </Dialogo>
  );
}
