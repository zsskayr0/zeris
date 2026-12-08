// O pdf.js publica o worker sem tipos. A prévia o carrega na própria página (sem Worker: a origem opaca não cria).
declare module "pdfjs-dist/build/pdf.worker.mjs" {
  export const WorkerMessageHandler: unknown;
}
