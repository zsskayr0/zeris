// Fluxo crítico de contas (spec F0 §5): instalação → convite → registro → login do convidado.
// Roda contra o servidor real com banco vazio; todos os nomes e senhas são sintéticos.
import { expect, type Page, test } from "@playwright/test";

const SENHA_ANA = "frase-sintetica-da-direcao";
const SENHA_BRUNO = "frase-sintetica-do-bruno";

async function entrar(page: Page, usuario: string, senha: string) {
  await page.getByLabel("Usuário").fill(usuario);
  await page.getByLabel("Senha", { exact: true }).fill(senha);
  await page.getByRole("button", { name: "Entrar" }).click();
}

test("instalação, convite, registro e login do convidado", async ({ page, browser }) => {
  await test.step("configuração inicial cria a Direção e entra", async () => {
    await page.goto("/");
    await expect(page).toHaveURL(/\/instalacao$/);
    await page.getByRole("button", { name: "Começar" }).click();
    await page.getByLabel("Nome da instituição").fill("Casa Sintética E2E");
    await page.getByRole("button", { name: "Continuar" }).click();
    await page.getByLabel("Seu nome").fill("Ana Sintética");
    await page.getByLabel("Usuário").fill("Ana.Direcao");
    await page.getByLabel("Senha", { exact: true }).fill(SENHA_ANA);
    await page.getByLabel("Repita a senha").fill(SENHA_ANA);
    await page.getByRole("button", { name: "Criar conta" }).click();
    await expect(page.getByRole("heading", { name: "Tudo pronto" })).toBeVisible();
    await expect(page.getByText("ana.direcao")).toBeVisible();
    await page.getByRole("button", { name: "Ir para o Início" }).click();
    await expect(page.getByRole("heading", { name: "Início" })).toBeVisible();
  });

  let link = "";
  await test.step("a Direção convida uma pessoa e recebe o link uma vez", async () => {
    await page.getByRole("button", { name: /^Perfil de / }).click();
    await page.getByRole("menuitem", { name: "Configurações" }).click();
    await expect(page).toHaveURL(/\?config=aparencia$/);
    const janela = page.getByRole("dialog", { name: "Configurações" });
    await janela.getByRole("button", { name: "Usuários" }).click();
    await expect(page).toHaveURL(/\?config=usuarios$/);
    await expect(janela.getByRole("heading", { name: "Usuários" })).toBeVisible();
    await page.getByRole("button", { name: "Convidar pessoa" }).click();
    const dialogo = page.getByRole("dialog", { name: "Convidar pessoa" });
    await dialogo.getByLabel("Nome da pessoa").fill("Bruno Sintético");
    await dialogo.getByRole("radio", { name: /Administrativo/ }).check();
    await dialogo.getByRole("button", { name: "Gerar link de convite" }).click();
    const campo = dialogo.getByLabel("Link");
    await expect(campo).toHaveValue(/\/convite\/.+/);
    link = await campo.inputValue();
    expect(new URL(link).origin).toBe(new URL(page.url()).origin);
    await dialogo.getByRole("button", { name: "Concluir" }).click();
    await expect(dialogo).toBeHidden();
    await expect(page.getByText(/Convidado por Ana Sintética/)).toBeVisible();
  });

  await test.step("a Direção sai; a entrada mostra a instituição", async () => {
    // Esc fecha a janela de Configurações e tira o ?config= da URL.
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog", { name: "Configurações" })).toBeHidden();
    await expect(page).toHaveURL(/\/$/);
    await page.getByRole("button", { name: /^Perfil de / }).click();
    await page.getByRole("menuitem", { name: "Sair" }).click();
    await expect(page.getByRole("heading", { name: "Entrar" })).toBeVisible();
    await expect(page.getByRole("main").getByText("Casa Sintética E2E")).toBeVisible();
  });

  // O convidado usa outro aparelho: contexto novo, sem o cookie da Direção.
  const outro = await browser.newContext();
  const convidado = await outro.newPage();
  await test.step("o convidado se registra pelo link e cai no Início", async () => {
    await convidado.goto(link);
    await expect(convidado.getByRole("heading", { name: "Olá, Bruno Sintético" })).toBeVisible();
    await expect(convidado.getByText(/Ana Sintética convidou você/)).toBeVisible();
    await convidado.getByLabel("Usuário").fill("bruno.s");
    await convidado.getByLabel("Senha", { exact: true }).fill(SENHA_BRUNO);
    await convidado.getByLabel("Repita a senha").fill(SENHA_BRUNO);
    await convidado.getByRole("button", { name: "Criar minha conta" }).click();
    await expect(convidado.getByRole("heading", { name: "Início" })).toBeVisible();
    await expect(convidado.getByText("Olá, Bruno.")).toBeVisible();
    await convidado.getByRole("button", { name: /^Perfil de / }).click();
    // Configurações vale para todos, mas sem Usuários nem Sistema para quem não administra.
    await convidado.getByRole("menuitem", { name: "Configurações" }).click();
    const secoes = convidado.getByRole("navigation", { name: "Seções das configurações" });
    await expect(secoes.getByRole("button", { name: "Aparência" })).toBeVisible();
    await expect(secoes.getByRole("button", { name: "Perfil" })).toBeVisible();
    await expect(secoes.getByRole("button", { name: "Usuários" })).toHaveCount(0);
    await expect(secoes.getByRole("button", { name: "Sistema" })).toHaveCount(0);
    await convidado.keyboard.press("Escape");
    await expect(convidado.getByRole("dialog", { name: "Configurações" })).toBeHidden();
  });

  await test.step("o convidado sai e entra de novo com o usuário escolhido", async () => {
    await convidado.getByRole("button", { name: /^Perfil de / }).click();
    await convidado.getByRole("menuitem", { name: "Sair" }).click();
    await entrar(convidado, "bruno.s", SENHA_BRUNO);
    await expect(convidado.getByRole("heading", { name: "Início" })).toBeVisible();
  });

  await test.step("o link não serve uma segunda vez", async () => {
    const terceiro = await browser.newContext();
    const p = await terceiro.newPage();
    await p.goto(link);
    await expect(p.getByText("Este link já foi usado.")).toBeVisible();
    await terceiro.close();
  });
  await outro.close();

  await test.step("a Direção vê a pessoa nova ativa e nenhum convite pendente", async () => {
    await entrar(page, "ana.direcao", SENHA_ANA);
    await expect(page.getByRole("heading", { name: "Início" })).toBeVisible();
    await page.goto("/ajustes/usuarios"); // endereço antigo: abre a janela na seção certa
    const lista = page.getByRole("list", { name: "Pessoas com acesso" });
    const linha = lista.getByRole("listitem").filter({ hasText: "Bruno Sintético" });
    await expect(linha.getByText(/Administrativo/)).toBeVisible();
    await expect(linha.getByText("Ativo", { exact: true })).toBeVisible();
    await expect(page.getByText("Nenhum convite esperando resposta.")).toBeVisible();
  });

  await test.step("a aparência escolhida é do perfil: vale ao entrar em outro aparelho (D26)", async () => {
    await page.getByRole("dialog", { name: "Configurações" }).getByRole("button", { name: "Aparência" }).click();
    const salvo = page.waitForResponse((r) => r.url().endsWith("/api/v1/eu/preferencias") && r.request().method() === "PATCH");
    await page.getByRole("radio", { name: "Claro" }).click();
    await page.getByRole("group", { name: "Cor de destaque" }).getByRole("button", { name: "Violeta" }).click();
    expect((await salvo).status()).toBe(200);

    const novo = await browser.newContext();
    const p = await novo.newPage();
    await p.goto("/");
    await entrar(p, "ana.direcao", SENHA_ANA);
    await expect(p.getByRole("heading", { name: "Início" })).toBeVisible();
    await expect(p.locator("html")).toHaveAttribute("data-tema", "claro");
    await expect(p.locator("html")).toHaveAttribute("style", /--matiz:\s*305/);
    await novo.close();
  });

  await test.step("foto de perfil: escolher, enquadrar, enviar e remover", async () => {
    // Imagem sintética desenhada no próprio navegador (faixas de cor), 900 x 600.
    const base64 = await page.evaluate(() => {
      const c = document.createElement("canvas");
      c.width = 900;
      c.height = 600;
      const ctx = c.getContext("2d")!;
      ["steelblue", "seagreen", "goldenrod"].forEach((cor, i) => {
        ctx.fillStyle = cor;
        ctx.fillRect(i * 300, 0, 300, 600);
      });
      return c.toDataURL("image/png").split(",")[1]!;
    });
    const janela = page.getByRole("dialog", { name: "Configurações" });
    await janela.getByRole("button", { name: "Perfil" }).click();
    await janela.getByTestId("entrada-arquivo").setInputFiles({
      name: "sintetica.png",
      mimeType: "image/png",
      buffer: Buffer.from(base64, "base64"),
    });
    const recorte = page.getByRole("dialog", { name: "Ajustar foto" });
    const moldura = recorte.getByRole("group", { name: "Enquadramento da foto" });
    await expect(moldura.locator("img")).toBeVisible();
    // Arrasta para a direita e aproxima pelo botão.
    const caixa = (await moldura.boundingBox())!;
    await page.mouse.move(caixa.x + caixa.width / 2, caixa.y + caixa.height / 2);
    await page.mouse.down();
    await page.mouse.move(caixa.x + caixa.width / 2 + 60, caixa.y + caixa.height / 2, { steps: 5 });
    await page.mouse.up();
    await recorte.getByRole("button", { name: "Aproximar" }).click();

    const enviado = page.waitForResponse((r) => r.url().endsWith("/api/v1/eu/foto") && r.request().method() === "PUT");
    await recorte.getByRole("button", { name: "Usar foto" }).click();
    const resposta = await enviado;
    expect(resposta.status()).toBe(200);
    expect(resposta.request().headers()["content-type"]).toBe("application/octet-stream");
    const { foto } = (await resposta.json()) as { foto: string };
    await expect(recorte).toBeHidden();
    // O aviso aparece na frente da janela de Configurações.
    await expect(janela.getByText("Foto atualizada.")).toBeVisible();
    // A foto aparece na casca (atrás da janela) e no Perfil, e carrega de verdade.
    const fotos = page.locator(`img[src$="/foto?v=${foto}"]`);
    await expect(fotos).toHaveCount(2);
    expect(await fotos.first().evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(512);

    await janela.getByRole("button", { name: "Remover foto" }).click();
    await expect(janela.getByText("Foto removida.")).toBeVisible();
    await expect(fotos).toHaveCount(0);
  });
});
