// Regras de conta espelhadas do servidor (crates/zeris-servidor/src/auth.rs). Só servem para avisar antes de
// enviar: quem decide é o servidor, e a mensagem dele aparece se as duas divergirem.
import { z } from "zod";

/** `SENHA_MIN_CARACTERES` [HIPÓTESE no servidor]. */
export const SENHA_MIN = 10;
export const NOME_MAX = 120;

export const REGRA_USUARIO =
  "De 3 a 32 caracteres: letras minúsculas sem acento, números, ponto, hífen ou sublinhado. Começa com letra.";
export const REGRA_SENHA = `Pelo menos ${SENHA_MIN} caracteres. Uma frase curta é mais fácil de lembrar.`;

/** Nome de usuário (D24): o servidor apara e passa para minúsculas antes de gravar; aqui também. */
export const campoUsuario = z
  .string()
  .trim()
  .toLowerCase()
  .min(1, "Escolha um nome de usuário.")
  .regex(/^[a-z][a-z0-9._-]{2,31}$/, "Use só o que a regra abaixo permite.");

export const campoNome = (vazio: string) =>
  z.string().trim().min(1, vazio).max(NOME_MAX, `Use no máximo ${NOME_MAX} caracteres.`);

export const campoSenhaNova = z.string().min(SENHA_MIN, `Use pelo menos ${SENHA_MIN} caracteres.`);

/** Senha nova + repetição, para `.refine` dos formulários. */
export const senhasConferem = (v: { senha: string; confirmacao: string }) => v.senha === v.confirmacao;
export const erroConfirmacao = { path: ["confirmacao"], message: "As senhas não conferem." };
