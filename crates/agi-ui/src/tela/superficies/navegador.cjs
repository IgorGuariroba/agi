// Uma sessão efêmera por aba. A entrada e a saída usam uma linha JSON por ação.
const readline = require("node:readline");
const path = require("node:path");
async function iniciar() {
  const { chromium } = require("playwright");
  const channel = require("node:fs").existsSync(chromium.executablePath()) ? "chromium" : "chrome";
  const browser = await chromium.launch({ channel, chromiumSandbox: true });
  const page = await browser.newPage({ viewport: { width: 800, height: 900 }, acceptDownloads: false });
  page.setDefaultTimeout(12000);
  const input = readline.createInterface({ input: process.stdin });
  input.on("close", () => browser.close());
  for await (const acao of input) {
    try {
      const dados = JSON.parse(acao);
      const { url, x, y, rolar, texto, voltar, html } = dados;
      if (html !== undefined) {
        const origem = "https://agi.invalid/";
        await page.context().route("**/*", route => {
          const destino = new URL(route.request().url());
          if (destino.href === origem) {
            return route.fulfill({
              contentType: "text/html; charset=utf-8",
              headers: { "Content-Security-Policy": "sandbox allow-scripts; default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob: https://agi.invalid; media-src data: blob:" },
              body: html,
            });
          }
          const imagem = dados.imagens?.[decodeURIComponent(destino.pathname)];
          if (destino.origin === "https://agi.invalid" && typeof imagem === "string") {
            return route.fulfill({ contentType: "image/png", body: Buffer.from(imagem, "base64") });
          }
          return route.abort();
        });
        await page.setViewportSize({width:800,height:570});
        await page.goto(origem, { waitUntil: "domcontentloaded" });
      } else if (dados.recarregar) await page.reload({ waitUntil: "domcontentloaded" });
      else if (dados.zoom !== undefined) await page.evaluate(z => { document.documentElement.style.zoom = String(z); }, dados.zoom);
      else if (dados.buscar !== undefined) await page.evaluate(t => window.find(t, false, false, true), dados.buscar);
      else if (url) {
        if (!/^https?:\/\//i.test(url)) throw Error("Use um endereço HTTP ou HTTPS.");
        await page.goto(url, { waitUntil: "domcontentloaded" });
      } else if (voltar) await page.goBack({waitUntil:"domcontentloaded"});
      else if (x !== undefined) await page.mouse.click(x, y);
      else if (rolar) await page.mouse.wheel(0, rolar);
      else if (texto !== undefined) {
        await page.keyboard.insertText(texto);
        await page.keyboard.press("Enter");
      }
      await page.waitForTimeout(300);
      await page.screenshot({ path: path.join(process.argv[1], "pagina.png") });
      console.log(JSON.stringify({ url: page.url() }));
    } catch (e) {
      console.log(JSON.stringify({ erro: e.message }));
    }
  }
}
iniciar().catch(e => { console.log(JSON.stringify({erro: e.message})); process.exitCode = 1; });
