/** Nome legível do aparelho para a lista de sessões ("Android · Chrome"). Não identifica a pessoa. */
export function nomeDoDispositivo(ua: string = globalThis.navigator?.userAgent ?? ""): string {
  const sistema = /Android/i.test(ua)
    ? "Android"
    : /iPhone|iPad/i.test(ua)
      ? "iOS"
      : /Windows/i.test(ua)
        ? "Windows"
        : /Mac OS X/i.test(ua)
          ? "Mac"
          : /Linux/i.test(ua)
            ? "Linux"
            : "Aparelho";
  const navegador = /Edg\//.test(ua)
    ? "Edge"
    : /Firefox\//.test(ua)
      ? "Firefox"
      : /Chrome\//.test(ua)
        ? "Chrome"
        : /Safari\//.test(ua)
          ? "Safari"
          : "navegador";
  return `${sistema} · ${navegador}`;
}
