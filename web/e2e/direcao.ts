// Conta sintética da Direção, comum aos fluxos e2e: todos rodam no mesmo servidor, um arquivo depois do outro (workers: 1).
import { expect, type Page } from "@playwright/test";

export const USUARIO_DIRECAO = "ana.direcao";
export const SENHA_DIRECAO = "frase-sintetica-da-direcao";

export async function entrar(page: Page, usuario: string, senha: string) {
  await page.getByLabel("Usuário").fill(usuario);
  await page.getByLabel("Senha", { exact: true }).fill(senha);
  await page.getByRole("button", { name: "Entrar" }).click();
}

/** Faz a configuração inicial se o banco ainda estiver vazio; senão, entra com a conta da Direção. */
export async function entrarComoDirecao(page: Page) {
  await page.goto("/");
  await expect(page).toHaveURL(/\/(instalacao|entrar)/);
  if (page.url().endsWith("/instalacao")) {
    await page.getByRole("button", { name: "Começar" }).click();
    await page.getByLabel("Nome da instituição").fill("Casa Sintética E2E");
    await page.getByRole("button", { name: "Continuar" }).click();
    await page.getByLabel("Seu nome").fill("Ana Sintética");
    await page.getByLabel("Usuário").fill(USUARIO_DIRECAO);
    await page.getByLabel("Senha", { exact: true }).fill(SENHA_DIRECAO);
    await page.getByLabel("Repita a senha").fill(SENHA_DIRECAO);
    await page.getByRole("button", { name: "Criar conta" }).click();
    await page.getByRole("button", { name: "Ir para o Início" }).click();
  } else {
    await entrar(page, USUARIO_DIRECAO, SENHA_DIRECAO);
  }
  await expect(page.getByRole("heading", { name: "Início" })).toBeVisible();
}
