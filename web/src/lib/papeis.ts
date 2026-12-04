import type { Papel } from "@/api/cliente";

export const PAPEIS: readonly Papel[] = ["direcao", "administrativo", "consulta"];

export const ROTULO_PAPEL: Record<Papel, string> = {
  direcao: "Direção",
  administrativo: "Administrativo",
  consulta: "Consulta",
};

/** Resumo do ADR 0013, para quem escolhe o papel saber o que está dando. */
export const DESCRICAO_PAPEL: Record<Papel, string> = {
  direcao: "Todos os dados, mais usuários, convites e estado do sistema.",
  administrativo: "Todos os dados. Não administra usuários nem o sistema.",
  consulta: "Só dados gerais e telefone. Pode enviar documentos.",
};
