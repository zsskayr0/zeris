import { afterEach, describe, expect, it } from "vitest";
import { travar, travasAtivas } from "@/lib/trava-rolagem";

afterEach(() => {
  document.documentElement.removeAttribute("style");
});

describe("trava de rolagem", () => {
  it("conta modais empilhados: só a última a sair libera a página", () => {
    const html = document.documentElement;
    const a = travar();
    const b = travar();
    expect(html.style.overflow).toBe("hidden");
    expect(travasAtivas()).toBe(2);
    a();
    expect(html.style.overflow).toBe("hidden");
    a(); // soltar duas vezes não desconta de novo
    expect(travasAtivas()).toBe(1);
    b();
    expect(html.style.overflow).toBe("");
    expect(travasAtivas()).toBe(0);
  });
});
