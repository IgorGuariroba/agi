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
      const { url, x, y, rolar, texto, voltar } = JSON.parse(acao);
      if (url) {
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
