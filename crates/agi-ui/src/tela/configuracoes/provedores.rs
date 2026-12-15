//! Configurações > Provedores: a lista dos Provedores e o painel do selecionado (casca.32–34).
//!
//! Claude e Codex sempre; depois os Agentes ativados na primeira tela. O status de Claude e
//! Codex vem do próprio executável (`claude auth status`, `codex login status`), numa thread, e
//! a versão vem de `<executável> --version`: a tela não espera nenhum dos dois.
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Ui, vec2};

use super::super::agentes::{self, ArquivoAgentes, Nivel, Personalizacao, Situacao};
use super::super::login_agente;
use super::super::primeira::{self, EXECUTAVEIS_OUTROS};

const LISTA: f32 = 260.;
const LINHA: f32 = 56.;
const TEXTO: Color32 = Color32::from_rgb(0xf5, 0xf5, 0xf5);
const FRACO: Color32 = Color32::from_rgb(0xa1, 0xa1, 0xa1);
const PRIMARIA: Color32 = Color32::from_rgb(0x34, 0x6b, 0xf1);

/// Um Provedor da lista.
#[derive(Clone, Debug)]
struct Item {
    /// Nome do Agente: chave em `agentes.json` e nome padrão de exibição.
    id: String,
    /// Nome do produto nas mensagens de status.
    produto: String,
    /// Executável padrão; `None` para o Agente que entra só pela conta (Grok Build).
    bin: Option<String>,
    /// Argumentos que saem com código 0 quando a conta está conectada; vazio: sem consulta.
    status: &'static [&'static str],
    /// Instância de "Adicionar Provedor": o interruptor "Ativar" grava `ativo` em `agentes.json`.
    /// `None` para os Provedores nativos e os Agentes ativados na primeira tela.
    ativo: Option<bool>,
}

fn principais() -> [Item; 2] {
    [
        Item {
            id: "Claude".to_owned(),
            produto: "Claude Code".to_owned(),
            bin: Some("claude".to_owned()),
            status: &["auth", "status"],
            ativo: None,
        },
        Item {
            id: "Codex".to_owned(),
            produto: "Codex".to_owned(),
            bin: Some("codex".to_owned()),
            status: &["login", "status"],
            ativo: None,
        },
    ]
}

/// Itens da lista: Claude e Codex, depois os Agentes ativados na primeira tela, na ordem do
/// arquivo, e por fim as instâncias (ativas ou não, para o interruptor religar).
fn itens(dados: &ArquivoAgentes) -> Vec<Item> {
    let mut lista = Vec::from(principais());
    for nome in &dados.ativados {
        let outros = primeira::outros();
        if let Some(i) = outros.iter().position(|(n, _, _)| n == nome) {
            lista.push(Item {
                id: outros[i].0.to_owned(),
                produto: outros[i].0.to_owned(),
                bin: EXECUTAVEIS_OUTROS[i].map(str::to_owned),
                status: &[],
                ativo: None,
            });
        }
    }
    // Instâncias criadas em "Adicionar Provedor" (casca.47), na ordem do id.
    for (id, instancia) in &dados.instancias {
        lista.push(Item {
            id: id.clone(),
            produto: instancia.nome_exibicao.clone(),
            bin: instancia
                .config
                .get("binaryPath")
                .and_then(|v| v.as_str())
                .map(str::to_owned),
            status: &[],
            ativo: Some(instancia.ativo),
        });
    }
    lista
}

/// Estado de um Provedor consultado ao abrir a página.
#[derive(Clone, Debug)]
struct Consulta {
    versao: Option<String>,
    situacao: Situacao,
}

#[derive(Debug, Default)]
pub(super) struct Pagina {
    selecionado: Option<String>,
    arquivo: Option<PathBuf>,
    pasta: Option<PathBuf>,
    dados: ArquivoAgentes,
    itens: Vec<Item>,
    consultas: Arc<Mutex<HashMap<String, Consulta>>>,
    consultado: bool,
}

impl Pagina {
    /// Onde `agentes.json` é lido e gravado.
    pub(super) fn usar_arquivo(&mut self, arquivo: PathBuf) {
        self.arquivo = Some(arquivo);
    }

    /// Pasta dos executáveis no lugar do `PATH` (testes).
    pub(super) fn usar_pasta(&mut self, pasta: PathBuf) {
        self.pasta = Some(pasta);
    }

    /// Abre a página com `id` selecionado (o primeiro, sem `id`) e consulta de novo.
    pub(super) fn abrir(&mut self, id: Option<&str>) {
        self.selecionado = id.map(str::to_owned);
        self.consultado = false;
    }

    pub(super) fn fechar(&mut self) {
        self.selecionado = None;
        self.consultado = false;
    }

    pub(super) fn mostrar(&mut self, ui: &mut Ui, erro: &mut Option<String>) {
        if !self.consultado {
            self.consultado = true;
            self.consultar(ui.ctx());
        }
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(LISTA);
                self.lista(ui, erro);
            });
            ui.add_space(24.);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                self.detalhe(ui, erro);
            });
        });
    }

    fn selecionado(&self) -> Option<usize> {
        let sel = self.selecionado.as_deref();
        self.itens
            .iter()
            .position(|i| Some(i.id.as_str()) == sel)
            .or_else(|| (!self.itens.is_empty()).then_some(0))
    }

    /// Relê `agentes.json` e refaz o status de cada Provedor: a conta é consultada numa thread.
    fn consultar(&mut self, ctx: &egui::Context) {
        self.dados = self.arquivo.as_deref().map_or_default(agentes::ler);
        self.itens = itens(&self.dados);
        if let Ok(mut m) = self.consultas.lock() {
            m.clear();
        }
        let pasta = self.pasta.clone();
        for item in self.itens.clone() {
            let caminho = self
                .dados
                .provedores
                .get(item.id.as_str())
                .and_then(|p| p.caminho.clone());
            let alvo = caminho.clone().or_else(|| item.bin.clone());
            let achado = alvo
                .as_deref()
                .and_then(|a| agentes::achar(pasta.as_deref(), a));
            let conta = !item.status.is_empty() && achado.is_some();
            let situacao = if conta {
                Situacao {
                    nivel: Nivel::Verificando,
                    texto: "Verificando…".to_owned(),
                }
            } else {
                agentes::situacao_outro(
                    pasta.as_deref(),
                    &item.produto,
                    item.bin.as_deref(),
                    caminho.as_deref(),
                )
            };
            if let Ok(mut m) = self.consultas.lock() {
                m.insert(
                    item.id.clone(),
                    Consulta {
                        versao: None,
                        situacao,
                    },
                );
            }
            let Some(executavel) = achado else {
                continue;
            };
            let (ctx, mapa) = (ctx.clone(), Arc::clone(&self.consultas));
            let (status, produto) = (item.status, item.produto);
            std::thread::spawn(move || {
                let versao = login_agente::versao(&executavel);
                let entrou = conta && login_agente::conectado(&executavel, status);
                if let Ok(mut m) = mapa.lock()
                    && let Some(c) = m.get_mut(item.id.as_str())
                {
                    c.versao = versao;
                    if conta {
                        c.situacao = if entrou {
                            Situacao {
                                nivel: Nivel::Pronto,
                                texto: "Pronto".to_owned(),
                            }
                        } else {
                            Situacao {
                                nivel: Nivel::Erro,
                                texto: format!("Não autenticado · {produto} não está conectado."),
                            }
                        };
                    }
                }
                ctx.request_repaint();
            });
        }
    }

    fn consulta(&self, id: &str) -> Option<Consulta> {
        self.consultas.lock().ok()?.get(id).cloned()
    }

    /// Nome de exibição: o personalizado, ou o padrão (o nome da instância, ou o do Agente).
    fn nome_de(&self, item: &Item) -> String {
        self.dados
            .provedores
            .get(item.id.as_str())
            .and_then(|p| p.nome.clone())
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| nome_padrao(item))
    }

    fn lista(&mut self, ui: &mut Ui, erro: &mut Option<String>) {
        let sel = self.selecionado();
        let mut clicado = None;
        let mut alternar = None;
        for (i, item) in self.itens.clone().iter().enumerate() {
            let nome = self.nome_de(item);
            let consulta = self.consulta(item.id.as_str());
            let (rect, resposta) = ui.allocate_exact_size(vec2(LISTA, LINHA), Sense::click());
            resposta.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::SelectableLabel,
                    true,
                    sel == Some(i),
                    nome.clone(),
                )
            });
            let resposta = resposta.on_hover_cursor(egui::CursorIcon::PointingHand);
            if resposta.clicked() {
                clicado = Some(i);
            }
            let pintor = ui.painter();
            if sel == Some(i) || resposta.hovered() {
                pintor.rect_filled(
                    rect,
                    CornerRadius::same(6),
                    ui.visuals().widgets.hovered.weak_bg_fill,
                );
            }
            if let Some(icone) = primeira::icone_do_agente(item.id.as_str()) {
                egui::Image::new(icone)
                    .fit_to_exact_size(vec2(16., 16.))
                    .paint_at(
                        ui,
                        Rect::from_min_size(rect.min + vec2(12., 12.), vec2(16., 16.)),
                    );
            }
            let fonte = FontId::proportional(14.);
            let topo = rect.min + vec2(36., 10.);
            let pintor = ui.painter();
            let largura = pintor
                .text(topo, egui::Align2::LEFT_TOP, &nome, fonte, TEXTO)
                .width();
            if let Some(v) = consulta.as_ref().and_then(|c| c.versao.as_deref()) {
                pintor.text(
                    topo + vec2(largura + 6., 2.),
                    egui::Align2::LEFT_TOP,
                    v,
                    FontId::monospace(11.),
                    FRACO,
                );
            }
            if let Some(c) = &consulta {
                pintor.circle_filled(rect.min + vec2(40., 40.), 3.5, c.situacao.cor());
                pintor.text(
                    rect.min + vec2(50., 40.),
                    egui::Align2::LEFT_CENTER,
                    c.situacao.curto(),
                    FontId::proportional(12.),
                    FRACO,
                );
            }
            // Interruptor "Ativar": só as instâncias o desligam; os nativos ficam ligados.
            if interruptor(ui, rect, item, &nome) {
                alternar = Some(item.id.clone());
            }
        }
        if let Some(i) = clicado {
            self.selecionado = Some(self.itens[i].id.clone());
        }
        if let Some(id) = alternar {
            self.alternar(&id, erro);
        }
        ui.add_space(8.);
        ui.add_enabled(false, egui::Button::new("+ Adicionar Provedor"));
    }

    fn detalhe(&mut self, ui: &mut Ui, erro: &mut Option<String>) {
        let Some(i) = self.selecionado() else {
            return;
        };
        let item = self.itens[i].clone();
        let pers = self
            .dados
            .provedores
            .get(item.id.as_str())
            .cloned()
            .unwrap_or_default();
        let consulta = self.consulta(item.id.as_str());
        let nome = self.nome_de(&item);
        titulo(
            ui,
            &nome,
            consulta.as_ref().and_then(|c| c.versao.as_deref()),
        );
        ui.add_space(12.);
        ui.label(RichText::new("Status").strong());
        if let Some(c) = &consulta {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(10., 16.), Sense::hover());
                ui.painter()
                    .circle_filled(r.center(), 3.5, c.situacao.cor());
                ui.label(&c.situacao.texto);
            });
        }
        ui.add_space(16.);
        legenda(ui, "Nome de exibição");
        let mut texto_nome = pers.nome.clone().unwrap_or_else(|| nome_padrao(&item));
        let campo =
            ui.add(egui::TextEdit::singleline(&mut texto_nome).desired_width(f32::INFINITY));
        rotular(ui, campo.id, "Nome de exibição");
        if campo.changed() {
            let nova = Personalizacao {
                nome: Some(texto_nome),
                ..pers.clone()
            };
            self.salvar(item.id.as_str(), nova, erro);
        }
        if let Some(padrao) = item.bin.as_deref() {
            ui.add_space(16.);
            ui.label(RichText::new("Execução").strong());
            legenda(ui, "Caminho do executável");
            let mut caminho = pers.caminho.clone().unwrap_or_else(|| padrao.to_owned());
            let campo =
                ui.add(egui::TextEdit::singleline(&mut caminho).desired_width(f32::INFINITY));
            rotular(ui, campo.id, "Caminho do executável");
            if campo.changed() {
                let nova = Personalizacao {
                    caminho: Some(caminho),
                    ..pers
                };
                self.salvar(item.id.as_str(), nova, erro);
                // Outro executável: a consulta refaz o status no quadro seguinte.
                self.consultado = false;
            }
        }
        ui.add_space(16.);
        ui.label(RichText::new("Ambiente").strong());
        ui.weak("Chaves de API, URLs base e outras configurações desta instância da CLI.");
        ui.add_enabled(false, egui::Button::new("+ Adicionar variável"));
    }

    /// Liga ou desliga a instância `id` (`ativo` em `agentes.json`); a lista é relida no quadro seguinte.
    fn alternar(&mut self, id: &str, erro: &mut Option<String>) {
        let Some(arquivo) = self.arquivo.clone() else {
            return;
        };
        let mut dados = agentes::ler(&arquivo);
        let Some(instancia) = dados.instancias.get_mut(id) else {
            return;
        };
        instancia.ativo = !instancia.ativo;
        match agentes::gravar(&arquivo, &dados) {
            Ok(()) => {
                *erro = None;
                self.consultado = false;
            }
            Err(e) => *erro = Some(format!("Não foi possível salvar os Provedores. {e}")),
        }
    }

    /// Grava a personalização de `id` em `agentes.json`, preservando o resto do arquivo.
    fn salvar(&mut self, id: &str, pers: Personalizacao, erro: &mut Option<String>) {
        let Some(arquivo) = self.arquivo.clone() else {
            return;
        };
        let mut dados = agentes::ler(&arquivo);
        if pers == Personalizacao::default() {
            dados.provedores.remove(id);
        } else {
            dados.provedores.insert(id.to_owned(), pers);
        }
        match agentes::gravar(&arquivo, &dados) {
            Ok(()) => {
                self.dados = dados;
                *erro = None;
            }
            Err(e) => *erro = Some(format!("Não foi possível salvar os Provedores. {e}")),
        }
    }
}

/// Interruptor "Ativar" no canto direito da linha: clicável só nas instâncias. Devolve `true`
/// quando foi clicado (a instância é ligada ou desligada).
fn interruptor(ui: &mut Ui, linha: Rect, item: &Item, nome: &str) -> bool {
    let trilho = Rect::from_min_size(
        Pos2::new(linha.right() - 40., linha.center().y - 8.),
        vec2(28., 16.),
    );
    let ligado = item.ativo.unwrap_or(true);
    let mut clicado = false;
    if item.ativo.is_some() {
        let resposta = ui.interact(
            trilho,
            ui.id().with(("ativar", item.id.as_str())),
            Sense::click(),
        );
        resposta.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::Checkbox,
                true,
                ligado,
                format!("Ativar {nome}"),
            )
        });
        clicado = resposta
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked();
    }
    let pintor = ui.painter();
    let cor = if ligado {
        PRIMARIA
    } else {
        Color32::from_gray(60)
    };
    pintor.rect_filled(trilho, CornerRadius::same(8), cor);
    let x_bolinha = if ligado {
        trilho.right() - 8.
    } else {
        trilho.left() + 8.
    };
    pintor.circle_filled(Pos2::new(x_bolinha, trilho.center().y), 6., Color32::WHITE);
    clicado
}

/// Nome padrão: o da instância ("Grok extra"); nos Provedores nativos, o id do Agente.
fn nome_padrao(item: &Item) -> String {
    if item.ativo.is_some() {
        item.produto.clone()
    } else {
        item.id.clone()
    }
}

/// Nome grande do Provedor e a versão ao lado, em fonte monoespaçada. Sem nó de acessibilidade,
/// para não repetir o nome da linha da lista.
fn titulo(ui: &mut Ui, nome: &str, versao: Option<&str>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.), Sense::hover());
    let pintor = ui.painter();
    let fim = pintor
        .text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            nome,
            FontId::proportional(18.),
            TEXTO,
        )
        .right();
    if let Some(v) = versao {
        pintor.text(
            Pos2::new(fim + 8., rect.center().y),
            egui::Align2::LEFT_CENTER,
            v,
            FontId::monospace(12.),
            FRACO,
        );
    }
}

/// Legenda de campo, sem nó de acessibilidade: o campo leva o nome.
fn legenda(ui: &mut Ui, texto: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.), Sense::hover());
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        texto,
        FontId::proportional(13.),
        FRACO,
    );
}

/// Dá ao campo o nome de acessibilidade da legenda.
fn rotular(ui: &Ui, id: egui::Id, rotulo: &str) {
    ui.ctx().accesskit_node_builder(id, |n| n.set_label(rotulo));
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn itens_listam_as_instancias_com_o_interruptor_e_o_caminho_do_config() {
        let mut dados = ArquivoAgentes::default();
        let instancia = |ativo, caminho: Option<&str>| agentes::Instancia {
            driver: "pi".to_owned(),
            nome_exibicao: "Pi".to_owned(),
            ativo,
            cor: None,
            config: caminho
                .map(|c| ("binaryPath".to_owned(), serde_json::Value::from(c)))
                .into_iter()
                .collect(),
        };
        dados
            .instancias
            .insert("pi".to_owned(), instancia(true, Some("/bin/pi")));
        dados
            .instancias
            .insert("pi_2".to_owned(), instancia(false, None));

        let lista = itens(&dados);
        let pi = lista.iter().find(|i| i.id == "pi");
        assert!(pi.is_some_and(|i| i.bin.as_deref() == Some("/bin/pi") && i.ativo == Some(true)));
        // A desligada continua na lista, com o interruptor desligado, para poder ser religada.
        let pi_2 = lista.iter().find(|i| i.id == "pi_2");
        assert!(pi_2.is_some_and(|i| i.ativo == Some(false)));
    }
}
