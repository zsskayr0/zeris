import { describe, expect, it } from "vitest";
import { nomeDoDispositivo } from "./dispositivo";

describe("nome do aparelho", () => {
  it.each([
    ["Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 Chrome/131.0 Mobile Safari/537.36", "Android · Chrome"],
    ["Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/131.0 Safari/537.36 Edg/131.0", "Windows · Edge"],
    ["Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0", "Windows · Firefox"],
    ["Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 Version/18.0 Mobile Safari/604.1", "iOS · Safari"],
    ["", "Aparelho · navegador"],
  ])("%s → %s", (ua, nome) => {
    expect(nomeDoDispositivo(ua)).toBe(nome);
  });
});
