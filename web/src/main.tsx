import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App, criarApp } from "@/app";
import { acompanharSistema } from "@/lib/tema";
import "./styles.css";

const raiz = document.getElementById("raiz");
if (!raiz) throw new Error("elemento #raiz ausente no index.html");

acompanharSistema();

createRoot(raiz).render(
  <StrictMode>
    <App app={criarApp()} />
  </StrictMode>,
);
