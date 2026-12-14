use super::{Destino, Icone, Painel, RichText, Ui, egui, vec2, visual};
use Icone::{
    Agenda, Atualizar, Bot, Chat, Diff, Dispositivo, Escudo, Geral, Git, Info, Labs, Manutencao,
    Mensagem, Microfone, Mundo, Paleta, Plug, Projetos, Rede, Servidor, Snapshot, Teclado,
};

const GRUPOS: &[(&str, &[(Icone, &str)])] = &[
    (
        "",
        &[
            (Geral, "Geral"),
            (Paleta, "Aparência"),
            (Mensagem, "Chat"),
            (Diff, "Diffs e pull requests"),
            (Teclado, "Atalhos de teclado"),
            (Microfone, "Voz"),
            (Snapshot, "SnapShots"),
        ],
    ),
    (
        "Agentes",
        &[
            (Bot, "Provedores"),
            (Plug, "Ferramentas"),
            (Chat, "Threads"),
            (Mundo, "Navegador"),
            (Dispositivo, "Dispositivos"),
            (Agenda, "Tarefas agendadas"),
        ],
    ),
    (
        "Código",
        &[
            (Projetos, "Projetos"),
            (Git, "Versões e issues"),
            (Rede, "Worktrees"),
        ],
    ),
    (
        "Conexões",
        &[(Servidor, "Ambientes"), (Escudo, "Compartilhamento")],
    ),
    (
        " ",
        &[
            (Manutencao, "Manutenção"),
            (Labs, "Labs"),
            (Info, "Sobre"),
            (Atualizar, "Atualizações"),
        ],
    ),
];

const BUSCA: &[(&str, &str)] = &[
    ("OpenRouter", "Voz"),
    ("Ler em voz alta", "Voz"),
    ("Provedor de voz", "Voz"),
    ("Modelo padrão", "Threads"),
    ("Modelo alternativo", "Threads"),
    ("Modelo de geração de texto", "Threads"),
    ("Sugerir próximo prompt", "Threads"),
    ("Permissões", "Threads"),
    ("Adicionar projeto começa em", "Threads"),
    ("Notificações de threads", "Geral"),
    ("Notificações no app", "Geral"),
    ("Itens de navegação", "Geral"),
    ("Ordem dos projetos", "Geral"),
    ("Seção Trabalhando", "Geral"),
    ("Confirmação ao arquivar", "Geral"),
    ("Barra lateral", "Geral"),
    ("Exibição", "Geral"),
];

impl Painel {
    pub(super) fn lateral(&mut self, ui: &mut Ui, altura: f32) -> Option<Destino> {
        self.pesquisa(ui);
        let busca = self.busca.trim().to_lowercase();
        let mut destino = None;
        egui::ScrollArea::vertical()
            .id_salt(("categorias", &busca))
            .auto_shrink([false, false])
            .max_height(altura - 98.)
            .show(ui, |ui| {
                let mut encontrou = false;
                if !busca.is_empty() {
                    for &(nome, pagina) in BUSCA {
                        if nome.to_lowercase().contains(&busca) {
                            encontrou = true;
                            if item(
                                ui,
                                if pagina == "Geral" { Geral } else { Chat },
                                nome,
                                self.pagina == pagina,
                                true,
                                Some(pagina),
                            ) {
                                self.pagina = pagina;
                                self.foco = Some(nome);
                                self.busca.clear();
                            }
                        }
                    }
                }
                for &(grupo, itens) in GRUPOS {
                    if !grupo.is_empty() && busca.is_empty() {
                        ui.add_space(10.);
                        if grupo != " " {
                            ui.horizontal(|ui| {
                                ui.add_space(1.);
                                ui.label(RichText::new(grupo).size(12.).weak());
                            });
                        }
                    }
                    for &(icone, nome) in itens {
                        if !nome.to_lowercase().contains(&busca) {
                            continue;
                        }
                        encontrou = true;
                        let disponivel = matches!(
                            nome,
                            "Geral"
                                | "Aparência"
                                | "Chat"
                                | "Voz"
                                | "Provedores"
                                | "Threads"
                                | "Projetos"
                                | "Ambientes"
                                | "Sobre"
                                | "Manutenção"
                                | "Atalhos de teclado"
                                | "Atualizações"
                        );
                        if item(ui, icone, nome, self.pagina == nome, disponivel, None) {
                            match nome {
                                "Atualizações" | "Manutenção" => {
                                    destino = Some(Destino::Atualizacoes);
                                }
                                _ => {
                                    self.pagina = nome;
                                    self.busca.clear();
                                    self.confirmar_total = false;
                                }
                            }
                        }
                    }
                }
                if !encontrou {
                    ui.weak("Nenhum resultado");
                }
            });
        perfil(ui);
        destino
    }
    fn pesquisa(&mut self, ui: &mut Ui) {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.;
        ui.horizontal(|ui| {
            Icone::Busca.mostrar(ui);
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.busca)
                    .frame(false)
                    .hint_text("Pesquisar")
                    .font(egui::FontId::monospace(14.))
                    .desired_width(ui.available_width() - 34.),
            );
            visual::rotulo(&r, "Pesquisar configurações");
            if !ui.ctx().wants_keyboard_input()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Slash))
            {
                r.request_focus();
            }
            if self.busca.is_empty() {
                ui.weak("/");
            } else if Icone::Limpar.botao(ui, "Limpar pesquisa").clicked() {
                self.busca.clear();
            }
        });
        ui.add_space(11.);
    }
}

fn item(
    ui: &mut Ui,
    icone: Icone,
    nome: &str,
    ativo: bool,
    disponivel: bool,
    grupo: Option<&str>,
) -> bool {
    let altura = if grupo.is_some() { 52. } else { 32. };
    let (r, resp) = ui.allocate_exact_size(
        vec2(ui.available_width(), altura),
        if disponivel {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    visual::rotulo(&resp, nome);
    let cor = if ativo {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    if ativo || resp.hovered() && disponivel {
        ui.painter().rect_filled(
            r,
            7,
            if ativo {
                ui.visuals().selection.bg_fill
            } else {
                ui.visuals().faint_bg_color
            },
        );
    }
    let y = r.top() + 16.;
    icone.imagem(16.).tint(cor).paint_at(
        ui,
        egui::Rect::from_center_size(egui::pos2(r.left() + 18., y), vec2(16., 16.)),
    );
    let texto = |t: &str, y: f32, tam: f32| {
        ui.painter()
            .with_clip_rect(ui.clip_rect().intersect(r))
            .text(
                egui::pos2(r.left() + 34., y),
                egui::Align2::LEFT_CENTER,
                t,
                egui::FontId::monospace(tam),
                cor,
            );
    };
    texto(nome, y, 14.);
    if let Some(grupo) = grupo {
        texto(grupo, y + 19., 11.);
    }
    if disponivel {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    } else {
        resp.on_hover_text("Ainda indisponível no AGI");
        false
    }
}

fn perfil(ui: &mut Ui) {
    let (rect, r) = ui.allocate_exact_size(vec2(30., 30.), egui::Sense::hover());
    let centro = rect.center();
    let p = ui.painter();
    p.circle_filled(centro, 14., egui::Color32::from_rgb(131, 86, 242));
    p.circle_filled(centro - vec2(0., 4.), 5., egui::Color32::WHITE);
    p.rect_filled(
        egui::Rect::from_center_size(centro + vec2(0., 7.), vec2(17., 8.)),
        4,
        egui::Color32::WHITE,
    );
    r.on_hover_text("Perfil local");
}
