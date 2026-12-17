"""Sintetiza a resposta e encaminha comandos do AGI ao mpv."""
import base64
import json
import os
from pathlib import Path
import re
import select
import socket
import subprocess
import sys
import tempfile
from urllib.request import Request, urlopen

API = "https://openrouter.ai/api/v1"
MODELOS = ("fish-audio/s3-pro:free", "heygen/heygen-voice-1-turbo:free",
           "fish-audio/s2.1-pro-free:free")


def sem_codigo(texto):
    linhas = []
    cerca = ""
    for linha in texto.splitlines():
        if cerca:
            if re.fullmatch(r"\s*" + cerca[0] + "{" + str(len(cerca)) + r",}\s*", linha):
                cerca = ""
        elif inicio := re.match(r"^\s*(```+|~~~+)", linha):
            cerca = inicio[1]
        else:
            linhas.append(linha.replace("`", ""))
    return "\n".join(linhas).strip()


def sintetizar(texto, chave, op):
    if chave:
        try:
            with urlopen(API + "/models?output_modalities=speech", timeout=5) as resposta:
                modelos = json.load(resposta)["data"]
            gratis = {m["id"] for m in modelos if m.get("pricing") == {"prompt": "0", "completion": "0"}}
            escolhido = MODELOS[op["modelo"]]
            for modelo in dict.fromkeys((escolhido, *MODELOS)):
                if modelo not in gratis:
                    continue
                dados = {"model": modelo, "input": texto, "response_format": "mp3"}
                if op["voz"].strip() and modelo == escolhido:
                    dados["voice"] = op["voz"].strip()
                for sincronizar in ([True, False] if op["sincronizar"] else [False]):
                    if sincronizar:
                        dados["timestamp_granularities"] = ["word"]
                    else:
                        dados.pop("timestamp_granularities", None)
                    pedido = Request(API + "/audio/speech", json.dumps(dados).encode(),
                                     {"Authorization": "Bearer " + chave,
                                      "Content-Type": "application/json"})
                    try:
                        with urlopen(pedido, timeout=60) as resposta:
                            if resposta.headers.get_content_maintype() == "audio":
                                audio = resposta.read()
                                if audio:
                                    return audio, []
                            elif sincronizar:
                                resultado = json.load(resposta)
                                return base64.b64decode(resultado["audio"]), resultado.get("words", [])
                    except (OSError, ValueError, KeyError):
                        continue
        except (OSError, ValueError, KeyError, IndexError):
            pass

    pasta = Path(os.environ.get("AGI_VOZ_DIR") or Path.home() / ".local/share/agi/voz")
    piper = pasta / "venv/bin/piper"
    modelo = pasta / "pt_BR-faber-medium.onnx"
    if not piper.exists() or not modelo.exists():
        sys.exit("Modelo de voz não instalado. Baixe-o em Configurações > Voz")
    try:
        return subprocess.check_output(
            [piper, "-m", modelo, "-f", "-"], input=texto.encode(),
            stderr=subprocess.PIPE), []
    except subprocess.CalledProcessError as erro:
        linhas = erro.stderr.decode(errors="replace").strip().splitlines()
        sys.exit("O Piper falhou: " + (linhas[-1] if linhas else f"código {erro.returncode}"))
    except OSError as erro:
        sys.exit(f"Não foi possível executar o Piper: {erro}")


def tocar(audio, palavras, velocidade):
    cliente, servidor = socket.socketpair()
    with cliente, servidor, tempfile.TemporaryFile() as arquivo:
        arquivo.write(audio)
        arquivo.seek(0)
        fd = servidor.fileno()
        comando = ["mpv", "--no-config", "--no-video", "--really-quiet",
                   f"--speed={velocidade / 100}", f"--input-ipc-client=fd://{fd}", "-"]
        try:
            player = subprocess.Popen(comando, stdin=arquivo, pass_fds=(fd,))
        except OSError:
            sys.exit("O mpv não foi encontrado. Instale o mpv")
        with player:
            servidor.close()
            cliente.sendall(b'{"command":["observe_property",1,"time-pos"]}\n')
            pendente = b""
            indice = 0
            anterior = None
            while player.poll() is None:
                prontos, _, _ = select.select([cliente, sys.stdin], [], [], 1)
                if sys.stdin in prontos:
                    linha = sys.stdin.readline()
                    if not linha:
                        player.terminate()
                        return
                    cliente.sendall(json.dumps({"command": json.loads(linha)}).encode() + b"\n")
                if cliente not in prontos:
                    continue
                bloco = cliente.recv(65536)
                if not bloco:
                    break
                pendente += bloco
                while b"\n" in pendente:
                    linha, pendente = pendente.split(b"\n", 1)
                    evento = json.loads(linha)
                    if evento.get("name") != "time-pos" or evento.get("data") is None:
                        continue
                    tempo = evento["data"]
                    while indice < len(palavras) and palavras[indice]["end"] <= tempo:
                        indice += 1
                    atual = palavras[indice] if indice < len(palavras) else None
                    palavra = atual["text"] if atual and atual["start"] <= tempo else ""
                    if anterior != palavra:
                        print(palavra, flush=True)
                        anterior = palavra
            if player.wait():
                sys.exit(1)


if __name__ == "__main__":
    op, texto = json.loads(sys.stdin.readline())
    if op["pular_codigo"]:
        texto = sem_codigo(texto)
    if not texto.strip():
        sys.exit(1)
    chave = ""
    if op["provedor"] == "OpenRouter":
        try:
            chave = subprocess.check_output(
                ["secret-tool", "lookup", "application", "agi", "provider", "openrouter"],
                timeout=30, text=True).strip()
        except (OSError, subprocess.SubprocessError):
            pass
    tocar(*sintetizar(texto, chave, op), op["velocidade"])
