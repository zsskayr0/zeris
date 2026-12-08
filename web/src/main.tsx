import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App, criarApp } from "@/app";
import "./styles.css";

const raiz = document.getElementById("raiz");
if (!raiz) throw new Error("elemento #raiz ausente no index.html");

createRoot(raiz).render(
  <StrictMode>
    <App app={criarApp()} />
  </StrictMode>,
);

// App instalável (ADR 0009): o service worker guarda só a casca (pwa/sw.js). Só no build: no `npm run dev` ele
// atrapalharia a recarga. Se o registro falhar, o ZERIS segue igual, só não abre sem rede.
if (import.meta.env.PROD && "serviceWorker" in navigator) {
  window.addEventListener("load", () => {
    navigator.serviceWorker.register("/sw.js").catch(() => undefined);
  });
}
