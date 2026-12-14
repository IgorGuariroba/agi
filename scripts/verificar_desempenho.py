"""Compara medições do Criterion feitas no mesmo executor, em diretórios limpos."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

RAIZ = Path(__file__).resolve().parents[1]
CENARIOS = (
    "codificar", "decodificar", "validar_anexo_1MiB", "commit_sqlite",
    "replay_1000", "distribuir_16", "quadro_100", "quadro_1000", "quadro_10000",
)
LIMITE = 1.25


def medir(raiz, destino, nome):
    ambiente = dict(os.environ, CRITERION_HOME=str(destino),
                    CARGO_TARGET_DIR=str(RAIZ / "target"))
    subprocess.run(["cargo", "bench", "--locked", "-p", "agi-ui", "--bench",
                    "desempenho", "--", "--noplot", "--save-baseline", nome],
                   cwd=raiz, env=ambiente, check=True)
    return {
        c: json.loads((destino / c / nome / "estimates.json").read_text())["median"]
        for c in CENARIOS
    }


def regrediu(base, atual):
    # Exige desaceleração além da margem mesmo nos extremos dos intervalos.
    return (atual["confidence_interval"]["lower_bound"] >
            LIMITE * base["confidence_interval"]["upper_bound"])


def comparar(base, atual):
    falhas = []
    for nome, medida in atual.items():
        tempo = medida["point_estimate"]
        variacao = ""
        if base:
            variacao = f' ({tempo / base[nome]["point_estimate"] - 1:+.1%})'
            if regrediu(base[nome], medida):
                falhas.append(nome)
        print(f"{nome}: {tempo:,.0f} ns{variacao}")
    if falhas:
        raise SystemExit("Regressão acima de 25% em " + ", ".join(falhas))


def executar(referencia):
    with tempfile.TemporaryDirectory() as pasta:
        destino = Path(pasta)
        base = None
        if referencia:
            sha = subprocess.check_output(
                ["git", "rev-parse", "--verify", "--end-of-options", referencia + "^{commit}"],
                cwd=RAIZ, text=True).strip()
            arquivo = "crates/agi-ui/benches/desempenho.rs"
            if subprocess.check_output(["git", "ls-tree", sha, "--", arquivo], cwd=RAIZ):
                anterior = destino / "anterior"
                anterior.mkdir()
                pacote = destino / "base.tar"
                subprocess.run(["git", "archive", "--output", pacote, sha], check=True, cwd=RAIZ)
                subprocess.run(["tar", "-xf", pacote, "-C", anterior], check=True)
                base = medir(anterior, destino, "anterior_agi")
            else:
                print("A revisão de base ainda não tem benchmarks. Medição inicial.")
        comparar(base, medir(RAIZ, destino, "atual_agi"))


class TesteRegressao(unittest.TestCase):
    def test_intervalos(self):
        def medida(inferior, superior):
            return {"confidence_interval": {"lower_bound": inferior, "upper_bound": superior}}
        base = medida(90, 100)
        self.assertFalse(regrediu(base, medida(125, 140)))
        self.assertFalse(regrediu(base, medida(95, 180)))
        self.assertTrue(regrediu(base, medida(126, 140)))


if __name__ == "__main__":
    executar(sys.argv[1] if len(sys.argv) > 1 else None)
