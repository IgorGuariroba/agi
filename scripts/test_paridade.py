"""Testes da interface pública da bancada de paridade."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
import unittest.mock

RAIZ = Path(__file__).resolve().parents[1]


class Verificacao(unittest.TestCase):
    def setUp(self):
        pasta = tempfile.TemporaryDirectory()
        self.addCleanup(pasta.cleanup)
        self.raiz = Path(pasta.name)
        self.docs = self.raiz / "docs/paridade"
        (self.docs / "inventario").mkdir(parents=True)
        for nome in ["vereditos.jsonl", "auditorias.jsonl"]:
            (self.docs / nome).touch()
        shutil.copy(RAIZ / "docs/paridade/inventario.schema.json", self.docs)
        shutil.copy(RAIZ / "ROADMAP.json", self.raiz)

    def verificar(self, *args, codigo=0):
        resultado = subprocess.run(
            [sys.executable, RAIZ / "scripts/verificar_paridade.py", *args],
            cwd=self.raiz, text=True, capture_output=True, timeout=15,
        )
        self.assertEqual(resultado.returncode, codigo, resultado.stderr + resultado.stdout)
        return resultado.stdout + resultado.stderr

    def test_inventario_vazio_permite_preparar_bancada_mas_impede_conclusao(self):
        self.assertIn("0 itens", self.verificar())
        self.assertIn("inventário vazio", self.verificar("--final", codigo=1))

    def gravar(self, **campos):
        item = dict(id="menu.1", titulo="Abrir", estados=["vazio"],
                    roteiro=dict(fixture="vazio", passos=["Clique"], esperado="Menu"),
                    comportamento="Abre o menu", medidas=[], textos=["Open"], atalhos=[],
                    persistencia="Nenhuma", fontes=["menu.ts:1"], fatia="P.2")
        item.update(campos)
        (self.docs / "inventario/menu.json").write_text(json.dumps([item]))

    def test_area_schema_e_ultimo_veredito(self):
        self.gravar(id="outra.1")
        self.verificar(codigo=1)
        self.gravar(titulo=" ")
        self.verificar(codigo=1)
        self.gravar()
        self.assertIn("pendente=1", self.verificar())
        self.veredito()
        self.assertIn("aprovado=1", self.verificar())
        self.veredito("bloqueio_valido", [dict(dimensao="serviço", esperado_regua="login",
                                                observado_agi="sem conta", evidencia="log")])
        self.assertIn("menu: bloqueio_valido=1", self.verificar())
        self.veredito("aprovado", [dict(dimensao="cor")])
        self.verificar(codigo=1)

    def test_medidas_conferem_com_o_dom_das_fontes(self):
        evidencia = self.raiz / "ev"
        evidencia.mkdir()
        (evidencia / "dom.json").write_text(json.dumps(
            [dict(tag="button", nome="Salvar", x=10.2, y=20, largura=30, altura=10)]))
        medida = lambda x: [dict(largura=1440, tema="escuro",
                                 valores=dict(botao=dict(x=x, y=20, largura=30, altura=10)))]
        self.gravar(fontes=["ev/dom.json"], medidas=medida(10))
        self.verificar()
        self.gravar(fontes=["ev/dom.json"], medidas=medida(42))
        self.assertIn("botao", self.verificar(codigo=1))
        trocada = medida(10)
        trocada[0]["valores"]["botao"]["nome"] = "Outro"
        self.gravar(fontes=["ev/dom.json"], medidas=trocada)
        self.assertIn("botao", self.verificar(codigo=1))
        self.gravar(fontes=["ausente/dom.json"], medidas=medida(42))
        self.verificar()

    def registrar(self, arquivo, **campos):
        with (self.docs / arquivo).open("a") as destino:
            dados = dict(tag_regua="v0.1.17-nightly.20261214.6235",
                         data="2025-01-02T12:00:00Z")
            dados.update(campos)
            print(json.dumps(dados), file=destino)

    def veredito(self, estado="aprovado", divergencias=None, commit="a"*40):
        self.registrar("vereditos.jsonl", id="menu.1", veredito=estado, commit=commit,
                       divergencias=divergencias or [], juiz="teste")

    def git(self, *args):
        return subprocess.check_output(
            ["git", "-c", "user.name=Teste", "-c", "user.email=teste@example.invalid",
             "-c", "commit.gpgsign=false", *args], cwd=self.raiz, text=True,
        ).strip()

    def alterar(self, arquivo):
        caminho = self.raiz / arquivo
        caminho.parent.mkdir(exist_ok=True)
        caminho.write_text("alterado")
        self.git("add", arquivo)
        self.git("commit", "-qm", arquivo)
        self.git("update-ref", "refs/remotes/origin/master", "HEAD")
        return self.git("rev-parse", "HEAD")

    def test_auditoria_e_veredito_acompanham_crates_na_master(self):
        from datetime import datetime, timezone
        self.git("init", "-qb", "master")
        with unittest.mock.patch.dict(os.environ, GIT_COMMITTER_DATE="2025-01-01T12:00:00Z"):
            base = self.alterar("crates/ui")
            docs = self.alterar("docs/nota")
        self.gravar()
        self.veredito(commit=base)
        self.verificar("--final", codigo=1)

        def auditar(commit, novidades, data="2025-01-02T12:00:00Z", escopo="regua_inteira"):
            self.registrar("auditorias.jsonl", commit_master=commit, escopo=escopo,
                           itens_novos=novidades, data=data)

        auditar(docs, [], escopo="menu")
        self.verificar("--final", codigo=1)
        auditar(docs, [], "2025-01-01T11:00:00Z")
        self.verificar("--final", codigo=1)
        auditar(docs, [])
        self.verificar("--final")
        auditar(docs, [{"titulo": "Outro"}])
        self.verificar("--final", codigo=1)
        with unittest.mock.patch.dict(os.environ, GIT_COMMITTER_DATE="2025-01-03T12:00:00Z"):
            atual = self.alterar("crates/daemon")
        auditar(docs, [], datetime.now(timezone.utc).isoformat())
        self.gravar(dispensa="Dispenso menu.1")
        self.verificar("--final", codigo=1)
        auditar(atual, [], datetime.now(timezone.utc).isoformat())
        self.verificar("--final")
        self.gravar()
        self.assertIn("menu.1", self.verificar("--final", codigo=1))


class Medicao(unittest.TestCase):
    def test_geometria_papel_cor_e_ausencia(self):
        from scripts.paridade import comparar_no
        base = dict(nome="Menu", x=10, y=0, largura=100, altura=20, papel="button")
        agi = dict(base, papel="Button", x=12, largura=104)
        self.assertEqual(comparar_no(base, agi, ["largura"]), [])
        self.assertIn("largura", str(comparar_no(base, agi, [])))
        self.assertIn("papel", str(comparar_no(base, dict(agi, papel="Link"), [])))
        self.assertIn("ausente", str(comparar_no(base, None, [])))

    def test_ancora_direita_compara_a_borda_direita(self):
        from scripts.paridade import comparar_no
        regua = dict(x=1001.6, y=82, largura=78.4, altura=28, papel="button")
        agi = dict(regua, x=957, largura=123, papel="Button")
        self.assertIn("x", str(comparar_no(regua, agi, ["largura"])))
        self.assertIn("largura", str(comparar_no(regua, agi, [], "direita")))
        traduzido = dict(agi, largura=82, x=998)
        self.assertEqual(comparar_no(regua, traduzido, ["largura"], "direita"), [])

    def test_eixos_de_texto_traduzido_ficam_para_o_juiz(self):
        from scripts.paridade import comparar_no
        regua = dict(x=10, y=0, largura=78, altura=28, papel="button")
        agi = dict(regua, largura=123, papel="Button")
        self.assertIn("largura", str(comparar_no(regua, agi, ["largura"])))
        self.assertEqual(comparar_no(regua, agi, ["largura"], traduzido=True), [])
        self.assertIn("largura", str(comparar_no(regua, agi, [], traduzido=True)))
        abaixo = dict(regua, y=regua["y"] - 20)
        self.assertIn("y", str(comparar_no(regua, abaixo, [])))
        self.assertEqual(comparar_no(regua, abaixo, [], reflui=["y"]), [])

    def test_vao_entre_botoes_vizinhos(self):
        from scripts.paridade import vaos_de_botoes, vaos_medidos
        botao = dict(papel="button", y=300, altura=24)
        dom = [dict(botao, nome="API key", x=560, largura=57),
               dict(botao, nome="Use a terminal", x=625, largura=93)]
        agi = [dict(botao, papel="Button", nome="Chave de API", x=560, largura=89),
               dict(botao, papel="Button", nome="Usar um terminal", x=661, largura=120)]
        self.assertIn("8 ≠ 12", str(vaos_de_botoes(dom, agi)))
        agi[1]["x"] = 657
        self.assertEqual(vaos_de_botoes(dom, agi), [])
        pares = [(dict(regua=r["nome"], agi=a["nome"]), r, a) for r, a in zip(dom, agi)]
        self.assertEqual(vaos_medidos(pares), [])
        agi[1]["x"] = 662
        self.assertIn("vão horizontal", str(vaos_medidos(pares)))

    def test_vao_vertical_respeita_reflui(self):
        from scripts.paridade import vaos_medidos
        cima = dict(x=0, y=0, largura=100, altura=20)
        baixo = dict(x=0, y=28, largura=100, altura=20)
        par = lambda c: [(dict(regua="A", agi="A"), cima, cima),
                         (c, baixo, dict(baixo, y=36))]
        self.assertIn("vão vertical", str(vaos_medidos(par(dict(regua="B", agi="B")))))
        self.assertEqual(vaos_medidos(par(dict(regua="B", agi="B", reflui=["y"]))), [])

    def test_foco_e_anel(self):
        from scripts.paridade import comparar_foco
        mapa = {"Turn on: fx": "Ativar: fx"}
        regua = dict(nome="Turn on: fx", papel="button", anel=True)
        self.assertEqual(comparar_foco(regua, dict(nome="Ativar: fx", papel="Button", anel=True), mapa), ([], []))
        self.assertIn("anel", str(comparar_foco(regua, dict(nome="Ativar: fx", papel="Button", anel=False), mapa)[0]))
        self.assertIn("foco", str(comparar_foco(regua, dict(nome="Ativar: Pi", papel="Button", anel=True), mapa)[0]))
        self.assertIn("só no lado", str(comparar_foco(regua, dict(nome="", papel="Window", anel=False), mapa)[0]))
        sem_anel = comparar_foco(dict(regua, anel=False), None, mapa)
        self.assertEqual(sem_anel[0], [])
        self.assertTrue(sem_anel[1])

    def test_texto_em_ingles(self):
        from scripts.paridade import textos_em_ingles
        dom = [dict(nome="ChatGPT account"), dict(nome="Codex"), dict(nome="Grok Build")]
        agi = [dict(nome=n, papel="Button") for n in ["ChatGPT account", "Codex", "Grok Build"]]
        erros = textos_em_ingles(dom, agi)
        self.assertEqual(len(erros), 1)
        self.assertIn("ChatGPT account", erros[0])
        self.assertEqual(textos_em_ingles(dom, agi, ["account"]), [])

    def test_texto_desenhado_fora_da_margem(self):
        from PIL import Image, ImageDraw
        from scripts.paridade import texto_na_caixa
        def imagem(x, y):
            img = Image.new("RGB", (200, 80))
            ImageDraw.Draw(img).rectangle((x, y, x + 40, y + 10), fill=(255, 255, 255))
            return img
        no = dict(papel="label", x=10, y=10, largura=150, altura=50)
        controle = dict(regua="OpenAI API key", agi="Chave de API da OpenAI")
        self.assertEqual(texto_na_caixa(imagem(10, 14), imagem(11, 13), controle, no, no), [])
        erros = texto_na_caixa(imagem(10, 14), imagem(60, 31), controle, no, dict(no, papel="Label"))
        self.assertIn("margem esquerda", str(erros))
        self.assertIn("margem superior", str(erros))

    def test_titulo_do_dom_equivale_a_heading(self):
        from scripts.paridade import comparar_no
        regua = dict(x=0, y=0, largura=10, altura=10, papel="h1")
        self.assertEqual(comparar_no(regua, dict(regua, papel="Heading"), []), [])

    def test_indice_escolhe_entre_rotulos_repetidos(self):
        from scripts.paridade import unico
        nos = [dict(nome="Add", x=1), dict(nome="Add", x=2), dict(nome="Outro", x=3)]
        with self.assertRaisesRegex(ValueError, "ambíguo"):
            unico(nos, "Add", "régua")
        self.assertEqual(unico(nos, "Add", "régua", 1)["x"], 2)
        with self.assertRaisesRegex(ValueError, "índice"):
            unico(nos, "Add", "régua", 2)

    def test_medida_antes_do_ultimo_clique_e_outra_condicao(self):
        from scripts.paridade import etapa
        roteiro = {"cliques": [{"regua": "a", "agi": "A"}, {"regua": "b", "agi": "B"}],
                   "controles": [{"regua": "depois", "agi": "Depois"}]}
        final = {"largura": 1440, "tema": "escuro"}
        self.assertEqual(etapa(final, roteiro),
                         ("1440-escuro", roteiro["cliques"], roteiro["controles"]))
        antes = dict(final, cliques=1, controles=[{"regua": "antes", "agi": "Antes"}])
        self.assertEqual(etapa(antes, roteiro),
                         ("1440-escuro-1-clique", roteiro["cliques"][:1], antes["controles"]))

    def test_sandbox_vira_erro_claro_antes_de_subir_a_regua(self):
        from scripts import paridade
        with unittest.mock.patch.object(paridade.tempfile, "mkstemp", side_effect=PermissionError):
            with self.assertRaisesRegex(RuntimeError, "fora do sandbox"):
                paridade.exigir_fora_do_sandbox()

    @unittest.skipUnless(os.environ.get("AGI_TESTAR_REGUA"), "requer régua congelada")
    def test_pareamento_e_captura(self):
        from scripts.paridade import BASE, capturar_web
        with tempfile.TemporaryDirectory(dir=BASE) as pasta:
            destino = Path(pasta)
            capturar_web(destino, 1280, 900, "escuro", [])
            self.assertGreater((destino / "regua.png").stat().st_size, 5000)
            dom = json.loads((destino / "dom.json").read_text())
            self.assertTrue(any(n["largura"] > 0 and n["fontSize"] for n in dom))

    def test_digitar_seleciona_o_campo_focado_e_insere_o_texto(self):
        from scripts.paridade import Pagina
        pagina = Pagina(ws=None)
        chamadas = []

        def cdp(metodo, **params):
            chamadas.append((metodo, params))
            return {"result": {"value": True}}

        pagina.cdp = cdp
        pagina.digitar("Grok extra")
        metodos = [m for m, _ in chamadas]
        self.assertIn("Input.insertText", metodos)
        self.assertEqual(
            [p for m, p in chamadas if m == "Input.insertText"],
            [{"text": "Grok extra"}])
        selecao = [p["expression"] for m, p in chamadas if m == "Runtime.evaluate"]
        self.assertTrue(any("select()" in e for e in selecao), selecao)
        # O campo é selecionado antes de inserir: a troca substitui o valor do Label.
        self.assertLess(metodos.index("Runtime.evaluate"), metodos.index("Input.insertText"))

    def test_evidencia_em_px_logicos_e_delta_e(self):
        from PIL import Image
        from scripts.paridade import compor
        with tempfile.TemporaryDirectory() as pasta:
            destino = Path(pasta)
            Image.new("RGB", (10, 20), "black").save(destino / "regua.png")
            Image.new("RGB", (10, 20), "white").save(destino / "agi.png")
            self.assertIn("ΔE", str(compor(destino, (10, 20), [[3, 5]])))
            with Image.open(destino / "lado-a-lado.png") as par:
                self.assertEqual(par.size, (20, 20))
                self.assertEqual(par.getpixel((0, 0)), (0, 0, 0))
                self.assertEqual(par.getpixel((10, 0)), (255, 255, 255))
            with self.assertRaises(ValueError):
                compor(destino, (10, 19), [])

    def test_amostra_relativa_segue_o_controle_em_cada_lado(self):
        from PIL import Image
        from scripts.paridade import compor, relativa
        with tempfile.TemporaryDirectory() as pasta:
            destino = Path(pasta)
            regua = Image.new("RGB", (10, 20), "black")
            regua.putpixel((3, 12), (255, 0, 0))
            regua.save(destino / "regua.png")
            agi = Image.new("RGB", (10, 20), "black")
            agi.putpixel((3, 7), (255, 0, 0))
            agi.save(destino / "agi.png")
            dom = [dict(nome="Copy link", x=1, y=10)]
            nos = [dict(nome="Copiar link", x=1, y=5)]
            ponto = relativa(dict(regua="Copy link", agi="Copiar link", dx=2, dy=2), dom, nos)
            self.assertEqual(ponto, [[3, 12], [3, 7]])
            self.assertEqual(compor(destino, (10, 20), [ponto]), [])

    def test_desktop_recusa_pid_fora_da_bancada(self):
        from scripts.paridade import desktop
        with self.assertRaises(ValueError):
            desktop(os.getpid())

    def test_perfil_exato_em_argv_e_titulo_do_electron(self):
        from scripts.paridade import perfil_isolado
        raiz = Path("/bancada/desktop.x")
        for separador in (b"\0", b" "):
            args = separador.join([b"t3code", b"--user-data-dir=/bancada/desktop.x/perfil",
                                   b"--ozone-platform=wayland"])
            self.assertTrue(perfil_isolado(args, raiz))
            self.assertFalse(perfil_isolado(args.replace(b"perfil", b"perfil2"), raiz))

    @unittest.skipUnless(os.environ.get("AGI_TESTAR_REGUA"), "requer régua congelada e Vulkan")
    def test_comparar_executa_roteiro_do_inventario_em_ambos_os_lados(self):
        from scripts.paridade import BASE, REGUA
        with tempfile.TemporaryDirectory(dir=BASE) as pasta:
            raiz = Path(pasta)
            docs = raiz / "docs/paridade"
            (docs / "inventario").mkdir(parents=True)
            shutil.copy(RAIZ / "docs/paridade/inventario.schema.json", docs)
            exemplo = dict(
                id="ensaio.1", titulo="Configuração inicial", estados=["vazio"],
                roteiro=dict(fixture="vazio", passos=["Abrir"], esperado="Iniciar",
                             controles=[dict(regua="Start without an agent",
                                             agi="Iniciar sem Agente")]),
                comportamento="Exibe opções", textos=["Start without an agent"],
                medidas=[dict(largura=1280, tema="escuro", valores=dict(altura=24))],
                atalhos=[], persistencia="Nenhuma", fontes=["dom.json"],
            )
            (docs / "inventario/ensaio.json").write_text(json.dumps([exemplo]))
            processo = subprocess.run(
                [sys.executable, RAIZ / "scripts/paridade.py", "comparar", "ensaio.1"],
                env=dict(os.environ, AGI_REGUA=str(REGUA)), cwd=raiz,
                capture_output=True, text=True, timeout=600,
            )
            self.assertIn(processo.returncode, (0, 1), processo.stderr)
            saida, = (raiz / "target/paridade/evidencias/ensaio.1").iterdir()
            for nome in ["dom.json", "aria.json", "agi.json", "lado-a-lado.png"]:
                self.assertTrue((saida / nome).stat().st_size, nome)
            erros = json.loads((saida / "divergencias.json").read_text())
            self.assertEqual(processo.returncode, int(bool(erros)))
            self.assertNotIn("especificação:", str(erros))


class Lote(unittest.TestCase):
    def test_expandir_faixa_e_ids_soltos(self):
        from scripts.paridade import expandir
        itens = {f"casca.{n}": {} for n in range(1, 60)}
        self.assertEqual(expandir(["casca.46-48", "casca.37"], itens),
                         ["casca.46", "casca.47", "casca.48", "casca.37"])
        with self.assertRaises(ValueError):
            expandir(["casca.99"], itens)


class Pixels(unittest.TestCase):
    def test_regiao_fora_do_texto_aparece_e_texto_fica_de_fora(self):
        from PIL import Image
        from scripts.paridade import regioes_de_pixels
        regua = Image.new("RGB", (200, 100))
        agi = regua.copy()
        agi.paste((200, 200, 200), (150, 10, 156, 90))  # barra de rolagem a mais
        agi.paste((200, 200, 200), (10, 10, 60, 30))    # texto traduzido
        regioes = regioes_de_pixels(regua, agi, [(10, 10, 50, 20)])
        self.assertEqual(len(regioes), 1)
        pixels, x0, y0, x1, y1 = regioes[0]
        self.assertTrue(x0 <= 153 <= x1 and y0 <= 12 and y1 >= 86, regioes)
        self.assertEqual(regioes_de_pixels(regua, agi, [(10, 10, 50, 20)], [(148, 8, 12, 90)]), [])
