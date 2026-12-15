// Índice da busca das Configurações: cada opção, a seção onde mora e palavras que a pessoa pode
// digitar para achá-la. O título é o mesmo da linha na tela (é dele que sai a âncora para onde a busca rola):
// ao criar, mover ou renomear uma opção, atualize aqui.
import { normalizarBusca } from "@/componentes/ui/seletor";

/** Âncora de uma opção (`tamanho-do-texto`). */
export const ancoraDe = (titulo: string) => normalizarBusca(titulo).replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");

type Entrada = [titulo: string, palavras: string];

const INDICE: Record<string, Entrada[]> = {
  perfil: [
    ["Nome", "meu nome conta dados"],
    ["Usuário", "login conta"],
    ["Papel", "perfil de acesso permissão direção administrativo consulta"],
    ["Senha", "trocar senha segurança"],
    ["Aparelhos conectados", "sessões sair encerrar celular computador dispositivos"],
  ],
  aparencia: [
    ["Tema", "escuro claro automático dark light modo noturno"],
    ["Cor de destaque", "matiz cores"],
    ["Fonte", "letra tipografia legibilidade"],
    ["Tamanho do texto", "zoom escala letra maior menor"],
    ["Densidade", "espaçamento compacta confortável"],
    ["Reduzir transparência", "desfoque vidro blur acessibilidade"],
    ["Animações", "movimento reduzir acessibilidade"],
    ["Menu lateral recolhido", "ícones barra lateral"],
    ["Cor do avatar", "foto perfil"],
    ["Símbolo do avatar", "foto perfil iniciais ícone"],
  ],
  usuarios: [
    ["Pessoas com acesso", "contas desativar papel redefinir senha"],
    ["Convites pendentes", "convidar pessoa link revogar"],
  ],
  cargos: [["Cargos da instituição", "cargo função salário reajuste tabela piso desativar"]],
  equipes: [["Plantões 12x36", "plantão equipe 12x36 turno diurno noturno âncora alternância horário líder supervisora"]],
  feriados: [
    ["Feriados de", "feriado data nacional estadual municipal expediente calendário"],
    ["Sugestões: nacionais de data fixa", "feriado nacional sugestão lei norma fonte"],
  ],
  departamentos: [["Departamentos da instituição", "departamento setor área lotação desativar"]],
  sindicatos: [["Sindicatos cadastrados", "sindicato cnpj contribuição sindical categoria desativar"]],
  "tipos-ocorrencia": [["Tipos lançados na grade", "tipo ocorrência falta atestado extra anotação atalho efeito desativar"]],
  fornecedores: [["Empresas do extra terceirizado", "fornecedor empresa terceirizado cnpj contato"]],
  valores: [
    ["Benefícios", "va vt vale alimentação transporte adiantamento marmita valor por dia reajuste histórico"],
    ["Extras", "valor extra plantão pix padrão reajuste histórico percentual contracheque"],
  ],
  rubricas: [["Colunas da folha", "rubrica código ordem rótulo folha do mês"]],
  sistema: [
    ["Proteção dos dados", "backup cópia de segurança restaurar"],
    ["Banco de dados", "integridade snapshot versão"],
    ["Documentos e disco", "espaço armazenamento"],
    ["Servidor", "versão do zeris sessões no ar"],
  ],
};

export type SecaoBuscavel = { id: string; rotulo: string; grupo: string };
export type Resultado<S extends SecaoBuscavel> = { chave: string; titulo: string; onde: string; secao: S; ancora: string };

/**
 * Busca sem acento e sem maiúsculas: todas as palavras digitadas precisam aparecer no título, nas palavras de apoio
 * ou no nome da seção. Só entram as seções que esta pessoa enxerga; quem bate no título vem primeiro.
 */
export function buscarConfiguracoes<S extends SecaoBuscavel>(consulta: string, secoes: readonly S[]): Resultado<S>[] {
  const termos = normalizarBusca(consulta).split(/\s+/).filter(Boolean);
  if (!termos.length) return [];
  const bate = (texto: string) => termos.every((t) => texto.includes(t));
  const achados: (Resultado<S> & { peso: number })[] = [];
  for (const secao of secoes) {
    const nome = normalizarBusca(`${secao.rotulo} ${secao.grupo}`);
    if (bate(nome)) achados.push({ chave: secao.id, titulo: secao.rotulo, onde: secao.grupo || "Conta", secao, ancora: "", peso: 0 });
    for (const [titulo, palavras] of INDICE[secao.id] ?? []) {
      const noTitulo = normalizarBusca(titulo);
      if (!bate(`${noTitulo} ${normalizarBusca(palavras)} ${nome}`)) continue;
      achados.push({
        chave: `${secao.id}#${titulo}`,
        titulo,
        onde: secao.grupo ? `${secao.grupo} › ${secao.rotulo}` : secao.rotulo,
        secao,
        ancora: ancoraDe(titulo),
        peso: bate(noTitulo) ? 1 : 2,
      });
    }
  }
  return achados.sort((a, b) => a.peso - b.peso);
}
