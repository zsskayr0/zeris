// CPF: só a forma (11 dígitos e dígitos verificadores). O servidor confere de novo e garante a unicidade.

export function soDigitos(t: string): string {
  return t.replace(/\D/g, "");
}

/** Máscara enquanto digita (três grupos de três com pontos, dois após o hífen), montada só dos dígitos. */
export function mascararCpf(t: string): string {
  const d = soDigitos(t).slice(0, 11);
  const partes = [d.slice(0, 3), d.slice(3, 6), d.slice(6, 9)].filter(Boolean).join(".");
  return d.length > 9 ? `${partes}-${d.slice(9)}` : partes;
}

function digito(base: string): number {
  const n = base.length + 1;
  const soma = [...base].reduce((t, c, i) => t + Number(c) * (n - i), 0);
  const resto = (soma * 10) % 11;
  return resto === 10 ? 0 : resto;
}

/** 11 dígitos, não todos iguais, com os dois dígitos verificadores certos. */
export function cpfValido(t: string): boolean {
  const d = soDigitos(t);
  if (d.length !== 11 || /^(\d)\1{10}$/.test(d)) return false;
  return digito(d.slice(0, 9)) === Number(d[9]) && digito(d.slice(0, 10)) === Number(d[10]);
}
