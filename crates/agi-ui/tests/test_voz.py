import importlib.util
import json
from pathlib import Path
import unittest
from unittest.mock import MagicMock, patch

spec = importlib.util.spec_from_file_location("voz", Path(__file__).parents[1] / "src/tela/voz.py")
voz = importlib.util.module_from_spec(spec)
spec.loader.exec_module(voz)


def resposta(dados):
    r = MagicMock()
    r.__enter__.return_value = r
    r.read.return_value = dados
    r.headers.get_content_maintype.return_value = "audio"
    return r


class Leitura(unittest.TestCase):
    def test_ordem_das_variantes_gratuitas(self):
        ids = ["fish-audio/s3-pro:free", "heygen/heygen-voice-1-turbo:free",
               "fish-audio/s2.1-pro-free:free"]
        catalogo = [{"id": i, "pricing": {"prompt": "0", "completion": "0"}} for i in ids]
        with patch.object(voz, "urlopen", side_effect=[
            resposta(json.dumps({"data": catalogo})), OSError(), OSError(), resposta(b"mp3")
        ]) as abrir:
            self.assertEqual(voz.sintetizar("Olá", "teste", {"modelo": 0, "voz": "", "sincronizar": False})[0], b"mp3")
            pedidos = [json.loads(c.args[0].data) for c in abrir.call_args_list[1:]]
            self.assertEqual([p["model"] for p in pedidos], ids)
            self.assertTrue(all(p["input"] == "Olá" for p in pedidos))

    def test_preco_nao_confirmado_usa_voz_local(self):
        modelos = [{"id": "fish-audio/s3-pro:free", "pricing": {"prompt": "0", "completion": "1"}},
                   {"id": "heygen/heygen-voice-1-turbo:free"}]
        with patch.object(voz, "urlopen", return_value=resposta(json.dumps({"data": modelos}))) as abrir, \
             patch.object(voz.subprocess, "check_output", return_value=b"wav"):
            self.assertEqual(voz.sintetizar("Olá", "teste", {"modelo": 0, "voz": "", "sincronizar": False})[0], b"wav")
            abrir.assert_called_once()


if __name__ == "__main__":
    unittest.main()
