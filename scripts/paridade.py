#!/usr/bin/env python3
"""Captura as duas interfaces em isolamento. Somente o juiz emite vereditos."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import base64
from contextlib import closing, contextmanager
import json
import os
from pathlib import Path
import re
import signal
import socket
import subprocess
import sys
import tempfile
import time
from urllib.request import urlopen

# Permite retomar a missão em um shell novo após preparar a bancada.
python_local = Path(__file__).resolve().parents[1] / "target/paridade/python/bin/python3"
if __name__ == "__main__" and sys.prefix == sys.base_prefix and python_local.is_file():
    os.execv(python_local, [str(python_local), *sys.argv])

from coloraide import Color
from PIL import Image, ImageDraw
import numpy as np
import websocket

if __package__:
    from .verificar_paridade import inventario
else:
    from verificar_paridade import inventario

BASE = Path("target/paridade").resolve()
REGUA = Path(os.environ.get("AGI_REGUA", BASE / "regua")).resolve()
CHROME = Path.home() / ".t3/tools/chrome-headless-shell/linux64"
EIXOS = ("x", "y", "largura", "altura")


def papel(nome):
    """Papel normalizado: os títulos h1–h6 do DOM equivalem a Heading no AccessKit, e os
    contêineres de texto `span`, `p` e `div` equivalem a Label e o `a` equivale a Link."""
    nome = nome.lower()
    if nome in ("span", "p", "div"):
        return "label"
    if nome == "a":
        return "link"
    return "heading" if re.fullmatch(r"h[1-6]", nome) else nome


def comparar_no(regua, agi, texto, ancora="esquerda", traduzido=False, reflui=()):
    """Compara posição e tamanho. Com `ancora` "direita", o x vira a borda direita:
    um botão alinhado à direita com texto traduzido muda de x sem divergir. Os eixos em
    `texto` têm ±5% com o mesmo texto e ficam para o juiz quando o texto foi traduzido.
    Os eixos em `reflui` mudam porque um texto traduzido antes do controle quebrou em outro
    número de linhas ou mudou de largura; também ficam para o juiz."""
    if not agi:
        return ["controle ausente no AGI"]
    erros = []
    if papel(regua["papel"]) != papel(agi["papel"]):
        erros.append(f"papel: {regua['papel']} ≠ {agi['papel']}")
    for eixo in EIXOS:
        if traduzido and eixo in texto or eixo in reflui:
            continue
        a, b = regua[eixo], agi[eixo]
        if eixo == "x" and ancora == "direita":
            a, b = a + regua["largura"], b + agi["largura"]
        margem = abs(a) * 0.05 if eixo in texto and not (eixo == "x" and ancora == "direita") else 2
        if abs(a - b) > margem:
            rotulo = "borda direita" if eixo == "x" and ancora == "direita" else eixo
            erros.append(f"{rotulo}: {a} ≠ {b}")
    return erros


def salvar(arquivo, dados):
    arquivo.write_text(json.dumps(dados, indent=2, ensure_ascii=False) + "\n")


@contextmanager
def processo(comando, raiz, log):
    ambiente = dict(PATH="/usr/bin:/bin", HOME=str(raiz), USER=os.environ["USER"],
                    LANG="C.UTF-8", T3CODE_HOME=str(raiz / "home"),
                    T3CODE_TELEMETRY_ENABLED="false", DO_NOT_TRACK="1",
                    GIT_CEILING_DIRECTORIES=str(raiz),
                    # Chromium e Electron deixam `.org.chromium.Chromium.*` no TMPDIR a cada
                    # execução; na raiz descartável eles somem com ela (61 mil em /tmp, 2026-12-15).
                    TMPDIR=str(raiz / "tmp"))
    (raiz / "tmp").mkdir(exist_ok=True)
    with (raiz / log).open("w") as saida:
        # Grupo próprio: o servidor deixa filhos (login de Agente, terminal) que precisam cair juntos.
        proc = subprocess.Popen(comando, cwd=raiz / "projeto", env=ambiente,
                                stdout=saida, stderr=subprocess.STDOUT,
                                stdin=subprocess.DEVNULL, start_new_session=True)
        try:
            yield proc
        finally:
            os.killpg(proc.pid, signal.SIGTERM)
            try:
                proc.wait(30)
            except subprocess.TimeoutExpired:
                os.killpg(proc.pid, signal.SIGKILL)
                proc.wait()
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass


def aguardar(condicao, descricao, proc=None, segundos=30):
    limite = time.monotonic() + segundos
    while time.monotonic() < limite:
        if proc and proc.poll() is not None:
            raise RuntimeError(f"{descricao}: processo terminou com {proc.returncode}")
        if resultado := condicao():
            return resultado
        time.sleep(0.1)
    raise TimeoutError(descricao)


def exigir_fora_do_sandbox():
    """O wrapper da régua precisa de /tmp e FUSE, que o sandbox dos agentes bloqueia."""
    try:
        descritor, caminho = tempfile.mkstemp(dir="/tmp", prefix="agi-paridade-")
    except OSError as erro:
        raise RuntimeError(
            "a régua precisa rodar fora do sandbox (o wrapper usa /tmp e FUSE): "
            "repita o comando com o sandbox desativado") from erro
    os.close(descritor)
    os.unlink(caminho)


@contextmanager
def servidor(raiz):
    exigir_fora_do_sandbox()
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        porta = s.getsockname()[1]
    comando = [REGUA / "t3", "serve", "--base-dir", raiz / "home", "--host", "127.0.0.1",
               "--port", str(porta), "--no-browser", raiz / "projeto"]
    with processo(comando, raiz, "servidor.log") as proc:
        padrao = rf"Pairing URL: (http://127\.0\.0\.1:{porta}/pair#token=[\w-]+)"
        par = aguardar(lambda: re.search(padrao, (raiz / "servidor.log").read_text()),
                       "URL local de pareamento", proc)
        yield par.group(1)


# Teclas do roteiro: código virtual, nome do código, tecla e texto que a tecla digita.
TECLAS = {"Tab": (9, "Tab", "Tab", None), "Enter": (13, "Enter", "Enter", "\r"),
          "Esc": (27, "Escape", "Escape", None), "Espaço": (32, "Space", " ", " ")}


class Pagina:
    def __init__(self, ws):
        self.ws = ws
        self.seq = 0

    def cdp(self, metodo, **params):
        self.seq += 1
        self.ws.send(json.dumps(dict(id=self.seq, method=metodo, params=params)))
        while True:
            resposta = json.loads(self.ws.recv())
            if resposta.get("id") == self.seq:
                if "error" in resposta:
                    raise RuntimeError(f"{metodo}: {resposta['error']}")
                return resposta["result"]

    def avaliar(self, expressao):
        dados = self.cdp("Runtime.evaluate", expression=expressao,
                         returnByValue=True, awaitPromise=True)
        if "exceptionDetails" in dados:
            raise RuntimeError(dados["exceptionDetails"]["text"])
        return dados["result"].get("value")

    @staticmethod
    def consulta(seletor):
        """Nós candidatos: CSS; com `texto=`, o botão ou a opção (`role="radio"`, como os
        Provedores do passo 1) cujo texto visível é exatamente esse."""
        if seletor.startswith("texto="):
            return (f"[...document.querySelectorAll('button, [role=radio]')].filter(b => "
                    f"b.innerText.trim() === {json.dumps(seletor[6:])})")
        return f"document.querySelectorAll({json.dumps(seletor)})"

    def _ponto(self, seletor):
        return aguardar(lambda: self.avaliar(f"""(() => {{
            const alvos = {self.consulta(seletor)};
            if (alvos.length !== 1) return null;
            // Rola até o controle (a lista do Registro é longa): sem isso, o clique cai fora da
            // janela e fecha o diálogo.
            alvos[0].scrollIntoView({{block: 'center'}});
            const r = alvos[0].getBoundingClientRect();
            return r.width && r.height && {{x:r.x+r.width/2, y:r.y+r.height/2}};
        }})()"""), f"controle único e visível: {seletor}")

    def clicar(self, seletor):
        ponto = self._ponto(seletor)
        for tipo in ["mousePressed", "mouseReleased"]:
            self.cdp("Input.dispatchMouseEvent", type=tipo, button="left", clickCount=1, **ponto)
        self.estabilizar()

    def passar(self, seletor):
        """`passar=<seletor>`: o ponteiro entra no controle e fica sobre ele (hover), sem clique."""
        self.cdp("Input.dispatchMouseEvent", type="mouseMoved", button="none", **self._ponto(seletor))
        self.estabilizar()

    def tecla(self, nome, vezes=1):
        """`tab=<n>` e `tecla=<Enter|Esc|Espaço>`: teclas enviadas à página com foco."""
        codigo, code, key, texto = TECLAS[nome]
        for _ in range(vezes):
            parametros = dict(key=key, code=code, windowsVirtualKeyCode=codigo,
                              nativeVirtualKeyCode=codigo)
            self.cdp("Input.dispatchKeyEvent", type="keyDown",
                     **parametros, **({"text": texto} if texto else {}))
            self.cdp("Input.dispatchKeyEvent", type="keyUp", **parametros)
            self.estabilizar()

    def digitar(self, texto):
        """`digitar=<texto>`: substitui o conteúdo do campo que tem o foco (o clique anterior o
        focou). Seleciona tudo e insere o texto como digitado (`Input.insertText`)."""
        self.avaliar("""(() => {
            const campo = document.activeElement;
            if (!campo || !('value' in campo)) throw new Error('nenhum campo com foco');
            campo.select();
            return true;
        })()""")
        self.cdp("Input.insertText", text=texto)
        self.estabilizar()

    def esperar(self, seletor):
        """Espera um controle único e visível aparecer, sem clicar (fluxo que instala em segundo
        plano, como o Agente do Registro: npm leva ~46 s). Use `espera=<seletor>` no roteiro."""
        aguardar(lambda: self.avaliar(f"""(() => {{
            const alvos = {self.consulta(seletor)};
            return alvos.length === 1 && alvos[0].getBoundingClientRect().width > 0;
        }})()"""), f"controle único e visível: {seletor}", segundos=240)
        self.estabilizar()

    def estabilizar(self):
        self.avaliar("""document.fonts.ready.then(() => new Promise(resolve =>
            requestAnimationFrame(() => requestAnimationFrame(() => resolve(true)))))""")


@contextmanager
def navegador(raiz):
    perfil = raiz / "chrome"
    porta = perfil / "DevToolsActivePort"
    # Reabrir a régua (`reiniciar`) reaproveita o perfil: o arquivo da abertura anterior sairia.
    porta.unlink(missing_ok=True)
    binario = max(CHROME.glob("*/chrome-headless-shell"), default=None)
    if not binario:
        raise FileNotFoundError(f"chrome-headless-shell ausente em {CHROME}")
    comando = [binario, f"--user-data-dir={perfil}", "--remote-debugging-port=0",
               "--disable-background-networking", "--no-first-run", "about:blank"]
    with processo(comando, raiz, "chrome.log") as proc:
        aguardar(lambda: porta.exists() and porta.stat().st_size, "CDP do Chrome", proc)
        numero = int(porta.read_text().splitlines()[0])
        with urlopen(f"http://127.0.0.1:{numero}/json/list", timeout=5) as resposta:
            aba = next(a for a in json.load(resposta) if a["type"] == "page")
        with closing(websocket.create_connection(aba["webSocketDebuggerUrl"], timeout=15,
                                         suppress_origin=True)) as ws:
            yield Pagina(ws)


DOM = """Array.from(document.querySelectorAll('body *')).flatMap(e => {
    const r = e.getBoundingClientRect(), s = getComputedStyle(e);
    if (!r.width || !r.height || s.visibility !== 'visible' || r.right <= 0 ||
        r.bottom <= 0 || r.x >= innerWidth || r.y >= innerHeight) return [];
    const estilo = {};
    for (const k of ['fontFamily','fontSize','fontWeight','lineHeight','whiteSpace',
         'textOverflow','color','backgroundColor','border','borderRadius','padding',
         'cursor','boxShadow','outline','transition','animation']) estilo[k] = s[k];
    return [{tag:e.localName, nome:e.ariaLabel || e.title || e.innerText?.slice(0,200),
        papel:e.role || e.localName, x:r.x, y:r.y, largura:r.width, altura:r.height, ...estilo}];
})"""


def aquietar(pagina, quieto=1.5, limite=15):
    """Espera o texto da página ficar igual por `quieto` segundos (fluxos que carregam em etapas)."""
    anterior, desde, fim = None, time.monotonic(), time.monotonic() + limite
    while time.monotonic() < fim:
        atual = pagina.avaliar("document.body.innerText")
        if atual != anterior:
            anterior, desde = atual, time.monotonic()
        elif time.monotonic() - desde >= quieto:
            break
        time.sleep(0.25)
    pagina.estabilizar()


def abrir_ui(pagina, url, largura, altura, tema):
    pagina.cdp("Emulation.setDeviceMetricsOverride", width=largura, height=altura,
               deviceScaleFactor=1, mobile=False)
    esquema = {"claro": "light", "escuro": "dark"}[tema]
    pagina.cdp("Emulation.setEmulatedMedia",
               features=[dict(name="prefers-color-scheme", value=esquema)])
    # Nenhuma aba externa abre: window.open devolve null, como um pop-up bloqueado
    # (casca.17). O AGI faz o mesmo com o `xdg-open` falso do exemplo `paridade`.
    pagina.cdp("Page.addScriptToEvaluateOnNewDocument",
               source="window.open = () => null;")
    pagina.cdp("Page.navigate", url=url)
    aguardar(lambda: pagina.avaliar("""location.protocol === 'http:' &&
        location.pathname !== '/pair' && document.querySelectorAll('button').length > 2"""),
        "pareamento local e carregamento da UI")
    pagina.estabilizar()
    pagina.avaliar("window.open = () => null")


def passo_web(pagina, seletor):
    """Um passo do roteiro: clique, `espera=`, `digitar=`, `passar=`, `tab=`, `tecla=`."""
    if seletor.startswith("espera="):
        pagina.esperar(seletor[len("espera="):])
    elif seletor.startswith("digitar="):
        pagina.digitar(seletor[len("digitar="):])
    elif seletor.startswith("passar="):
        pagina.passar(seletor[len("passar="):])
    elif seletor.startswith("tab="):
        pagina.tecla("Tab", int(seletor[len("tab="):]))
    elif seletor.startswith("tecla="):
        pagina.tecla(seletor[len("tecla="):])
    else:
        pagina.clicar(seletor)
    # Cada passo pode carregar o seguinte em etapas: aquietar espera o texto parar de mudar.
    aquietar(pagina)


def capturar_web(destino, largura, altura, tema, cliques):
    """Roda o roteiro na régua. `reiniciar` fecha o servidor e o navegador e os abre de novo
    sobre a mesma home (o estado guardado pelo servidor continua); só a última abertura captura."""
    segmentos = [[]]
    for passo in cliques:
        if passo == "reiniciar":
            segmentos.append([])
        else:
            segmentos[-1].append(passo)
    with tempfile.TemporaryDirectory(dir=BASE, prefix="web-") as tmp:
        raiz = Path(tmp)
        (raiz / "projeto").mkdir()
        for indice, passos in enumerate(segmentos):
            ultimo = indice == len(segmentos) - 1
            with servidor(raiz) as url, navegador(raiz) as pagina:
                abrir_ui(pagina, url, largura, altura, tema)
                for seletor in passos:
                    passo_web(pagina, seletor)
                if not ultimo:
                    continue
                if pagina.avaliar("[innerWidth,innerHeight,devicePixelRatio]") != [largura, altura, 1]:
                    raise RuntimeError("escala ou tamanho inesperado")
                salvar(destino / "dom.json", pagina.avaliar(DOM))
                arvore = pagina.cdp("Accessibility.getFullAXTree")["nodes"]
                salvar(destino / "aria.json", arvore)
                png = pagina.cdp("Page.captureScreenshot", format="png")
                (destino / "regua.png").write_bytes(base64.b64decode(png["data"]))


def compor(destino, tamanho, pontos):
    erros = []
    par = Image.new("RGB", (tamanho[0] * 2, tamanho[1]))
    for indice, nome in enumerate(["regua", "agi"]):
        with Image.open(destino / f"{nome}.png") as imagem:
            if imagem.size != tamanho:
                raise ValueError(f"{nome}: tamanho inesperado {imagem.size}")
            par.paste(imagem.convert("RGB"), (indice * tamanho[0], 0))
    par.save(destino / "lado-a-lado.png")
    for ponto in pontos:
        # `[x, y]` vale para os dois lados; `[[x, y], [x, y]]` traz um ponto por lado.
        lados = ponto if isinstance(ponto[0], list) else [ponto, ponto]
        for x, y in lados:
            if not (0 <= x < tamanho[0] and 0 <= y < tamanho[1]):
                raise ValueError(f"amostra fora da janela: {x}, {y}")
        cores = [Color("srgb", [v / 255 for v in par.getpixel((x + deslocamento, y))])
                 for (x, y), deslocamento in zip(lados, [0, tamanho[0]])]
        delta = cores[0].delta_e(cores[1], method="2000")
        if delta > 2:
            onde = ", ".join(map(str, lados[0]))
            erros.append(f"cor ({onde}): ΔE2000={delta:.3f}")
    return erros


# Diferença de pixels fora dos textos: mostra ao implementador o que o `comparar` por
# controles não vê (barra de rolagem, ícone, recorte, mensagem fora do lugar).
CELULA = 8
LIMIAR_CANAL = 40
MINIMO_REGIAO = 24
REGIAO_RELEVANTE = 150


def caixas_de_texto(nos):
    """Caixas de uma linha (até 40 px) com nome: textos e botões, que a tradução muda."""
    for no in nos:
        if no.get("nome") and "\n" not in str(no["nome"]) and no.get("largura") \
                and 0 < no.get("altura", 0) <= 40:
            yield no["x"], no["y"], no["largura"], no["altura"]


def regioes_de_pixels(regua, agi, textos, ignorar=()):
    """Regiões (pixels, x0, y0, x1, y1) onde régua e AGI diferem fora dos textos."""
    a = np.asarray(regua.convert("RGB"), dtype=np.int16)
    b = np.asarray(agi.convert("RGB"), dtype=np.int16)
    # Um pixel só diverge se nenhum vizinho do outro lado, a até 2 px, tem a mesma cor:
    # bordas deslocadas dentro da tolerância de geometria (±2 px) ficam de fora.
    dif = np.ones(a.shape[:2], dtype=bool)
    preenchido = np.pad(b, ((2, 2), (2, 2), (0, 0)), mode="edge")
    for dy in range(5):
        for dx in range(5):
            vizinho = preenchido[dy:dy + a.shape[0], dx:dx + a.shape[1]]
            dif &= np.abs(a - vizinho).max(axis=2) > LIMIAR_CANAL
    for x, y, largura, altura in [*textos, *ignorar]:
        x0, y0 = max(int(x) - 2, 0), max(int(y) - 2, 0)
        dif[y0:int(y + altura) + 3, x0:int(x + largura) + 3] = False
    altura, largura = dif.shape
    grade = dif[:altura - altura % CELULA, :largura - largura % CELULA].reshape(
        altura // CELULA, CELULA, largura // CELULA, CELULA).sum(axis=(1, 3))
    ativo = grade >= 3
    visto = np.zeros_like(ativo)
    saida = []
    for i, j in zip(*np.nonzero(ativo)):
        if visto[i, j]:
            continue
        pilha, celulas = [(i, j)], []
        visto[i, j] = True
        while pilha:
            ci, cj = pilha.pop()
            celulas.append((ci, cj))
            for ni in (ci - 1, ci, ci + 1):
                for nj in (cj - 1, cj, cj + 1):
                    if 0 <= ni < ativo.shape[0] and 0 <= nj < ativo.shape[1] \
                            and ativo[ni, nj] and not visto[ni, nj]:
                        visto[ni, nj] = True
                        pilha.append((ni, nj))
        pixels = int(sum(grade[c] for c in celulas))
        if pixels >= MINIMO_REGIAO:
            linhas, colunas = zip(*celulas)
            saida.append((pixels, int(min(colunas)) * CELULA, int(min(linhas)) * CELULA,
                          (int(max(colunas)) + 1) * CELULA, (int(max(linhas)) + 1) * CELULA))
    return sorted(saida, reverse=True)


def marcar_pixels(destino, regioes):
    """`pixels.png`: o lado a lado com as regiões diferentes marcadas nos dois lados."""
    with Image.open(destino / "lado-a-lado.png") as par:
        par = par.convert("RGB")
        desenho = ImageDraw.Draw(par)
        meio = par.width // 2
        for pixels, x0, y0, x1, y1 in regioes:
            cor = (255, 64, 64) if pixels >= REGIAO_RELEVANTE else (255, 200, 0)
            for deslocamento in (0, meio):
                desenho.rectangle((x0 + deslocamento, y0, x1 + deslocamento, y1), outline=cor,
                                  width=2)
        par.save(destino / "pixels.png")


def perfil_isolado(argumentos, raiz):
    # Electron pode reescrever argv como um único título separado por espaços.
    perfil = f"--user-data-dir={raiz}/perfil".encode()
    return perfil in argumentos.replace(b"\0", b" ").split()


def desktop(pid):
    proc = Path(f"/proc/{pid}")
    raiz = (proc / "cwd").resolve(strict=True).parent
    if (raiz.parent != BASE or not raiz.name.startswith("desktop.")
            or not perfil_isolado((proc / "cmdline").read_bytes(), raiz)
            or int((raiz / "pid").read_text()) != pid):
        raise ValueError("PID fora da bancada desktop")
    janelas = json.loads(subprocess.check_output(["omarchy", "computer", "windows", "--json"]))
    alvos = [j for j in janelas["windows"] if j["pid"] == pid and j["class"] == "com.t3tools.T3Code"]
    if len(alvos) != 1:
        raise ValueError("janela isolada ausente ou ambígua")
    janela = alvos[0]
    dados = json.loads(subprocess.check_output([
        "omarchy", "computer", "controls", "--window", janela["address"], "--boxes", "--json"
    ]))
    if dados["window"]["address"] != janela["address"]:
        raise ValueError("janela mudou durante a leitura")
    salvar(raiz / "desktop.json", dict(janela=janela, controles=dados["controls"]))
    print(raiz / "desktop.json")


def unico(nos, nome, lado, indice=None):
    """O nó com o rótulo; `indice` escolhe entre rótulos repetidos, na ordem do documento."""
    encontrados = [no for no in nos if no.get("nome") == nome]
    if indice is not None:
        if indice >= len(encontrados):
            raise ValueError(f"{lado}: índice {indice} fora dos {len(encontrados)} nós {nome!r}")
        return encontrados[indice]
    if len(encontrados) > 1:
        raise ValueError(f"{lado}: rótulo ambíguo {nome!r}; use \"indice\" no controle")
    return encontrados[0] if encontrados else None


def relativa(amostra, dom, agi):
    """Amostra presa a um controle (`dx`, `dy` do canto superior esquerdo), um ponto por lado:
    acompanha o controle quando a tradução muda a quebra de linha e desloca a tela."""
    pontos = []
    for nos, lado, chave in [(dom, "régua", "regua"), (agi, "AGI", "agi")]:
        no = unico(nos, amostra[chave], lado, amostra.get("indice") if chave == "regua" else None)
        if not no:
            raise ValueError(f"{lado}: amostra presa a {amostra[chave]!r} ausente")
        pontos.append([round(no["x"] + amostra["dx"]), round(no["y"] + amostra["dy"])])
    return pontos


def etapa(medida, roteiro):
    """Condição, cliques e controles de uma medida.

    Uma medida com `cliques` para depois desse número de cliques do roteiro
    (o estado de antes do clique final) e compara os próprios `controles`.
    """
    nome = f"{medida['largura']}-{medida['tema']}"
    cliques = roteiro.get("cliques", [])
    if "cliques" in medida:
        n = medida["cliques"]
        nome += f"-{n}-clique" + ("s" if n != 1 else "")
        cliques = cliques[:n]
    return nome, cliques, medida.get("controles", roteiro.get("controles", []))


def medir(destino, medida, roteiro):
    largura, tema = medida["largura"], medida["tema"]
    altura = 844 if largura == 390 else 900
    if tema not in ("claro", "escuro"):
        return [f"tema requer medição manual: {tema}"]
    _, cliques, controles = etapa(medida, roteiro)
    capturar_web(destino, largura, altura, tema, [c["regua"] for c in cliques])
    # `agi_registro` troca o Registro ACP por um fixo, sem rede (casca.50–51).
    opcoes = [f"--registro={roteiro['agi_registro']}"] if "agi_registro" in roteiro else []
    comando = [*EXEMPLO, destino, str(largura), str(altura), tema, *opcoes,
               *(c["agi"] for c in cliques)]
    resultado = subprocess.run(comando, env=dict(os.environ, TMPDIR=str(BASE)), timeout=600)
    if resultado.returncode == 3:
        return [f"tema ausente no AGI: {tema}"]
    resultado.check_returncode()
    dom = json.loads((destino / "dom.json").read_text())
    # `TextRun` é o texto interno de um Label do egui: o mesmo nome aparece duas vezes.
    agi = [no for no in json.loads((destino / "agi.json").read_text())
           if no["papel"] != "TextRun"]
    pontos = [amostra if isinstance(amostra, list) else relativa(amostra, dom, agi)
              for amostra in medida.get("amostras", [])]
    erros = compor(destino, (largura, altura), pontos)
    with Image.open(destino / "regua.png") as regua, Image.open(destino / "agi.png") as imagem:
        textos = [*caixas_de_texto(dom), *caixas_de_texto(agi)]
        regioes = regioes_de_pixels(regua, imagem, textos, medida.get("ignorar_pixels", []))
    salvar(destino / "pixels.json", regioes)
    marcar_pixels(destino, regioes)
    for pixels, x0, y0, x1, y1 in regioes:
        if pixels >= REGIAO_RELEVANTE:
            print(f"  aviso pixels: ({x0},{y0})-({x1},{y1}) {pixels} px", flush=True)
    for controle in controles:
        nome = controle["regua"]
        no = unico(dom, nome, "régua", controle.get("indice"))
        if not no:
            erros.append(f"especificação: {nome!r} ausente na régua")
            continue
        outro = unico(agi, controle["agi"], "AGI", controle.get("indice_agi"))
        for erro in comparar_no(no, outro, controle.get("texto", []),
                                controle.get("ancora", "esquerda"),
                                controle["regua"] != controle["agi"],
                                controle.get("reflui", ())):
            erros.append(f"{nome}: {erro}")
    return erros


# Regiões de pixels relevantes por item, para o resumo do lote.
PIXELS = {}

# Comando do exemplo `paridade`; `lote` troca pelo binário já compilado.
EXEMPLO = ["cargo", "run", "--quiet", "--locked", "-p", "agi-ui", "--example", "paridade", "--"]


def compilar_exemplo():
    """Compila o exemplo uma vez e passa a chamar o binário direto (medições em paralelo)."""
    saida = subprocess.run(["cargo", "build", "--quiet", "--locked", "-p", "agi-ui", "--example",
                            "paridade", "--message-format=json"], check=True, text=True,
                           capture_output=True).stdout
    for linha in saida.splitlines():
        msg = json.loads(linha)
        if msg.get("reason") == "compiler-artifact" and msg["target"]["name"] == "paridade":
            EXEMPLO[:] = [msg["executable"]]
            return
    raise RuntimeError("binário do exemplo paridade não encontrado")


def expandir(ids, itens):
    """`casca.46-53` vira casca.46…casca.53; ids sem faixa passam direto."""
    saida = []
    for pedido in ids:
        faixa = re.fullmatch(r"(\w+)\.(\d+)-(\d+)", pedido)
        if faixa:
            area, ini, fim = faixa.group(1), int(faixa.group(2)), int(faixa.group(3))
            saida += [f"{area}.{n}" for n in range(ini, fim + 1)]
        else:
            saida.append(pedido)
    for chave in saida:
        if chave not in itens:
            raise ValueError(f"item desconhecido: {chave}")
    return saida


def lote(chaves, itens, paralelo):
    """Compara vários itens em paralelo e resume um código por item."""
    compilar_exemplo()

    def um(chave):
        inicio = time.monotonic()
        # Uma falha de medição (porta, navegador, binário recompilado) ganha uma nova tentativa.
        for _ in range(2):
            try:
                codigo = comparar(chave, itens[chave])
                break
            except (OSError, ValueError, RuntimeError, subprocess.SubprocessError,
                    websocket.WebSocketException) as erro:
                print(f"{chave}: falha de medição: {erro}", flush=True)
                codigo = 2
        return chave, codigo, time.monotonic() - inicio

    with ThreadPoolExecutor(max_workers=paralelo) as fila:
        resultados = list(fila.map(um, chaves))
    print("\nResumo:")
    for chave, codigo, segundos in resultados:
        regioes = PIXELS.get(chave, [])
        aviso = f"; {len(regioes)} região(ões) de pixels, ver pixels.png" if regioes else ""
        print(f"  {chave}: {('ok', 'divergências', 'falha')[codigo]} ({segundos:.0f} s){aviso}")
    return max((r[1] for r in resultados), default=0)


def comparar(chave, item):
    roteiro = item["roteiro"]
    if not roteiro.get("controles") or not item["medidas"]:
        raise ValueError("roteiro requer execução manual")
    pasta = BASE / "evidencias" / chave
    pasta.mkdir(parents=True, exist_ok=True)
    falhas = {}
    for medida in item["medidas"]:
        nome = etapa(medida, roteiro)[0]
        if not re.fullmatch(r"[\w -]+", nome) or nome in falhas:
            raise ValueError(f"condição inválida ou duplicada: {nome}")
        destino = Path(tempfile.mkdtemp(prefix=nome + "-", dir=pasta))
        erros = medir(destino, medida, roteiro)
        salvar(destino / "divergencias.json", erros)
        PIXELS.setdefault(chave, []).extend(
            r for r in json.loads((destino / "pixels.json").read_text())
            if r[0] >= REGIAO_RELEVANTE)
        falhas[nome] = erros
        print(f"{chave} {destino}", *erros, sep="\n  ", flush=True)
    return int(any(falhas.values()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    comandos = parser.add_subparsers(required=True, dest="comando")
    comandos.add_parser("desktop").add_argument("pid", type=int)
    comparar_p = comandos.add_parser("comparar", help="Um ou mais ids; faixas como casca.46-53.")
    comparar_p.add_argument("id", nargs="+")
    comparar_p.add_argument("-j", type=int, default=4, help="Itens medidos em paralelo (lote).")
    comandos.add_parser("ensaio", help="Confere a primeira tela sem aprovar itens.")
    args = parser.parse_args()
    BASE.mkdir(parents=True, exist_ok=True)
    if args.comando == "desktop":
        desktop(args.pid)
        return 0
    if args.comando == "ensaio":
        item = dict(roteiro=dict(controles=[dict(regua="Start without an agent",
                                                  agi="Iniciar sem Agente")]),
                    medidas=[dict(largura=1280, tema="escuro", amostras=[[10, 10]])])
        return comparar("ensaio", item)
    itens = inventario()
    chaves = expandir(args.id, itens)
    if len(chaves) == 1:
        return comparar(chaves[0], itens[chaves[0]])
    return lote(chaves, itens, args.j)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError,
            websocket.WebSocketException) as erro:
        print(f"Falha de medição: {erro}", file=sys.stderr)
        sys.exit(2)
