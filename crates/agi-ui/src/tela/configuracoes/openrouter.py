"""Autorização OpenRouter por PKCE no navegador ou chave pela entrada padrão."""
import base64
import hashlib
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import secrets
import subprocess
import sys
import time
from urllib.parse import parse_qs, urlencode, urlsplit
from urllib.request import Request, urlopen
import webbrowser

API = "https://openrouter.ai/api/v1"


def entrar():
    verificador = secrets.token_urlsafe(48)
    desafio = base64.urlsafe_b64encode(hashlib.sha256(verificador.encode()).digest()).rstrip(b"=")
    caminho = "/callback/" + secrets.token_urlsafe(24)
    codigo = None

    class Retorno(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            nonlocal codigo
            url = urlsplit(self.path)
            if url.path != caminho:
                self.send_error(404)
                return
            codigo = parse_qs(url.query).get("code", [""])[0]
            self.send_response(200)
            self.send_header("Content-Type", "text/plain; charset=utf-8")
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write("Volte ao AGI para conferir a conexão.".encode())

    with HTTPServer(("127.0.0.1", 0), Retorno) as servidor:
        parametros = urlencode({
            "callback_url": f"http://127.0.0.1:{servidor.server_port}{caminho}",
            "code_challenge": desafio, "code_challenge_method": "S256", "key_label": "AGI",
        })
        if not webbrowser.open("https://openrouter.ai/auth?" + parametros):
            sys.exit(2)
        servidor.timeout = 1
        limite = time.monotonic() + 180
        while codigo is None and time.monotonic() < limite:
            servidor.handle_request()
    if not codigo:
        sys.exit(2)
    dados = {"code": codigo, "code_verifier": verificador, "code_challenge_method": "S256"}
    pedido = Request(API + "/auth/keys", json.dumps(dados).encode(), {"Content-Type": "application/json"})
    with urlopen(pedido, timeout=15) as resposta:
        return json.load(resposta)["key"]


def salvar(chave):
    if not chave or any(c.isspace() for c in chave):
        sys.exit(3)
    pedido = Request(API + "/key", headers={"Authorization": "Bearer " + chave})
    with urlopen(pedido, timeout=15) as resposta:
        if not isinstance(json.load(resposta).get("data"), dict):
            sys.exit(3)
    try:
        subprocess.run(["secret-tool", "store", "--label=AGI · OpenRouter",
                        "application", "agi", "provider", "openrouter"],
                       input=chave.encode(), check=True, timeout=45)
    except (OSError, subprocess.SubprocessError):
        sys.exit(4)


if __name__ == "__main__":
    try:
        salvar(entrar() if sys.argv[1] == "login" else sys.stdin.read().strip())
    except (OSError, ValueError, KeyError):
        sys.exit(3)
