import "@testing-library/jest-dom/vitest";
import { cleanup, configure } from "@testing-library/react";
import { afterEach, vi } from "vitest";
import { esquecerFalha } from "@/lib/conexao";

// As telas são carregadas sob demanda: a primeira importação de cada uma é lenta quando a máquina está ocupada.
configure({ asyncUtilTimeout: 5000 });

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  esquecerFalha();
  // Cada teste começa com as preferências padrão (o cache fica num cookie, que o jsdom guarda entre testes).
  if (typeof document !== "undefined") document.cookie = "zeris-pref=; Path=/; Max-Age=0";
});

// O jsdom não implementa rolagem; a restauração de rolagem do roteador chama scrollTo.
if (typeof window !== "undefined") window.scrollTo = (() => {}) as typeof window.scrollTo;

// O jsdom não implementa o `<dialog>` modal. Imitação mínima: abre, fecha e avisa com `close`.
if (typeof HTMLDialogElement !== "undefined" && typeof HTMLDialogElement.prototype.showModal !== "function") {
  HTMLDialogElement.prototype.showModal = function showModal(this: HTMLDialogElement) {
    this.setAttribute("open", "");
  };
  HTMLDialogElement.prototype.close = function close(this: HTMLDialogElement) {
    if (!this.hasAttribute("open")) return;
    this.removeAttribute("open");
    this.dispatchEvent(new Event("close"));
  };
}
