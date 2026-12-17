use super::super::modelo_voz::{Modelo, TAMANHO};
use super::super::voz::{Leitura, velocidade};
use super::{Icone, RichText, Ui, egui, grupo, linha, vec2};
use crate::dispositivo::{LeituraVoz, ProvedorVoz};
use std::io::{self, Write};
use std::process::{Child, Command, Stdio};

#[derive(Default)]
pub(super) struct PainelVoz {
    aberto: bool,
    previa: Option<Leitura>,
    chave: String,
    processo: Option<Child>,
    erro: Option<&'static str>,
}

impl std::fmt::Debug for PainelVoz {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PainelVoz").finish_non_exhaustive()
    }
}

impl Drop for PainelVoz {
    fn drop(&mut self) {
        if let Some(mut filho) = self.processo.take() {
            let _ = filho.kill();
            let _ = filho.wait();
        }
    }
}

impl PainelVoz {
    pub fn aberta(&self) -> bool {
        self.aberto
    }

    pub fn mostrar(&mut self, ui: &mut Ui, op: &mut LeituraVoz, modelo: &mut Modelo) {
        modelo.acompanhar(ui.ctx());
        if let Some(p) = &mut self.previa
            && let Some(ok) = p.terminou(ui.ctx())
        {
            self.previa = None;
            if !ok {
                self.erro = Some("Falha ao reproduzir a prévia. Confira o provedor e o mpv.");
            }
        }
        grupo(ui, "Ler em voz alta", |ui| {
            let antes = op.provedor;
            self.provedor(ui, &mut op.provedor);
            if antes != op.provedor {
                self.previa = None;
                self.erro = None;
            }
            if op.provedor == ProvedorVoz::Desativado {
                return;
            }
            if op.provedor == ProvedorVoz::OpenRouter {
                opcoes_nuvem(ui, op);
            }
            if op.provedor == ProvedorVoz::Piper {
                modelos_locais(ui, modelo);
            }
            ui.separator();
            linha(
                ui,
                "Velocidade",
                "Velocidade de reprodução.",
                false,
                |ui| {
                    velocidade(ui, &mut op.velocidade, 160.);
                },
            );
            if op.provedor == ProvedorVoz::OpenRouter {
                ui.separator();
                linha(
                    ui,
                    "Sincronização de palavras",
                    "Mostra a palavra atual quando o modelo fornece marcações de tempo.",
                    false,
                    |ui| {
                        super::geral::alternar(ui, "Sincronizar palavras", &mut op.sincronizar);
                    },
                );
            }
            ui.separator();
            linha(
                ui,
                "Pular blocos de código",
                "Lê o texto e os identificadores em linha sem narrar os blocos de código.",
                false,
                |ui| {
                    super::geral::alternar(ui, "Ignorar blocos de código", &mut op.pular_codigo);
                },
            );
            ui.separator();
            linha(
                ui,
                "Prévia",
                "Reproduz uma amostra curta com o provedor de voz selecionado.",
                false,
                |ui| {
                    if self.previa.is_some() {
                        if ui.button("Parar prévia").clicked() {
                            self.previa = None;
                        }
                    } else if ui.button("Reproduzir prévia").clicked() {
                        self.erro = None;
                        if op.provedor == ProvedorVoz::Piper && !modelo.instalado() {
                            self.erro = Some("Baixe o modelo de voz antes de reproduzir a prévia.");
                            return;
                        }
                        match Leitura::iniciar(
                            agi_protocolo::ThreadId(String::new()),
                            0,
                            "Olá! Esta é uma prévia da leitura em voz alta no AGI.",
                            op,
                            modelo.pasta(),
                        ) {
                            Ok(p) => self.previa = Some(p),
                            Err(_) => self.erro = Some("Não foi possível iniciar a prévia."),
                        }
                    }
                },
            );
            if !self.aberto
                && let Some(erro) = self.erro
            {
                ui.colored_label(ui.visuals().error_fg_color, erro);
            }
        });
    }

    fn provedor(&mut self, ui: &mut Ui, atual: &mut ProvedorVoz) {
        linha(
            ui,
            "Provedor de voz",
            "Leia respostas concluídas com o botão de reproduzir ao lado de Copiar. Provedores na nuvem recebem o texto da resposta.",
            false,
            |ui| {
                if *atual == ProvedorVoz::OpenRouter
                    && Icone::Chave.botao(ui, "Alterar chave de API").clicked()
                {
                    self.aberto = true;
                }
                let nome = match atual {
                    ProvedorVoz::Desativado => "Desativado",
                    ProvedorVoz::Piper => "Modelo local",
                    ProvedorVoz::OpenRouter => "OpenRouter",
                };
                let seletor = egui::ComboBox::from_id_salt("provedor_voz")
                    .width(204.)
                    .selected_text(nome)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(atual, ProvedorVoz::Desativado, "Desativado");
                        ui.weak("Neste dispositivo");
                        ui.selectable_value(atual, ProvedorVoz::Piper, "Modelo local");
                        ui.weak("Nuvem via este dispositivo");
                        if ui
                            .selectable_label(*atual == ProvedorVoz::OpenRouter, "OpenRouter")
                            .clicked()
                        {
                            self.aberto = true;
                            self.erro = None;
                        }
                    });
                super::visual::rotulo(&seletor.response, nome);
            },
        );
    }

    fn iniciar(&mut self, login: bool) -> io::Result<()> {
        let mut filho = Command::new("python3")
            .args([
                "-I",
                "-c",
                include_str!("openrouter.py"),
                if login { "login" } else { "chave" },
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        if let Some(mut entrada) = filho.stdin.take()
            && !login
        {
            entrada.write_all(self.chave.trim().as_bytes())?;
        }
        self.chave.clear();
        self.processo = Some(filho);
        self.erro = None;
        Ok(())
    }

    fn acompanhar(&mut self, ctx: &egui::Context, atual: &mut ProvedorVoz) {
        let Some(filho) = &mut self.processo else {
            return;
        };
        match filho.try_wait() {
            Ok(None) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
                return;
            }
            Ok(Some(status)) if status.success() => {
                *atual = ProvedorVoz::OpenRouter;
                self.aberto = false;
            }
            Ok(Some(status)) if status.code() == Some(4) => {
                self.erro = Some(
                    "Não foi possível salvar no chaveiro. Verifique o secret-tool e desbloqueie o chaveiro.",
                );
            }
            Ok(Some(status)) if status.code() == Some(2) => {
                self.erro = Some("O login não foi concluído. Tente novamente ou cole a chave.");
            }
            _ => {
                self.erro = Some(
                    "Não foi possível validar a chave. Confira sua conexão e tente novamente.",
                );
            }
        }
        self.processo = None;
    }

    pub fn dialogo(&mut self, ctx: &egui::Context, atual: &mut ProvedorVoz) {
        self.acompanhar(ctx, atual);
        if !self.aberto {
            return;
        }
        let mut cancelar = false;
        let mut login = false;
        let mut salvar = false;
        let ocupado = self.processo.is_some();
        let modal = egui::Modal::new("ativar_openrouter".into())
            .frame(egui::Frame::window(&ctx.style()).inner_margin(24).corner_radius(6))
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 80.).min(396.));
                ui.spacing_mut().item_spacing.y = 12.;
                ui.horizontal_top(|ui| {
                    ui.add_sized([ui.available_width()-36., 48.], egui::Label::new(RichText::new("Ler respostas em voz alta com OpenRouter?").strong().size(19.)).wrap());
                    cancelar = Icone::Limpar.botao(ui, "Fechar conexão").clicked();
                });
                ui.weak("As respostas que você reproduz são enviadas ao OpenRouter por este dispositivo. O AGI usa apenas modelos gratuitos. A chave fica no chaveiro do sistema.");
                ui.add_enabled_ui(!ocupado, |ui| {
                    login = ui.button("Entrar com o OpenRouter").clicked();
                    ui.vertical_centered(|ui| { ui.weak("ou cole uma chave de API"); });
                    let campo = ui.add(egui::TextEdit::singleline(&mut self.chave).password(true).hint_text("Informe a chave de API").desired_width(f32::INFINITY));
                    if !self.aberto || ui.memory(|m| m.focused().is_none()) { campo.request_focus(); }
                    salvar = campo.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                });
                if ocupado { ui.weak("Aguardando confirmação do OpenRouter…"); }
                if let Some(erro) = self.erro { ui.colored_label(ui.visuals().error_fg_color, erro); }
                ui.separator();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let botao = egui::Button::new("Salvar e ativar").fill(ui.visuals().selection.bg_fill).min_size(vec2(142., 28.));
                    salvar |= ui.add_enabled(!ocupado && !self.chave.trim().is_empty(), botao).clicked();
                    cancelar |= ui.button("Cancelar").clicked();
                });
            });
        if cancelar || modal.should_close() {
            *self = Self::default();
        } else if !ocupado
            && (login || (salvar && !self.chave.trim().is_empty()))
            && self.iniciar(login).is_err()
        {
            self.erro =
                Some("Não foi possível iniciar a conexão. Verifique a instalação do Python 3.");
        }
    }
}

/// "Modelos": o Piper baixado uma vez nesta máquina, que lê as respostas sem o texto sair dela.
fn modelos_locais(ui: &mut Ui, modelo: &mut Modelo) {
    ui.separator();
    linha(
        ui,
        "Modelos",
        "Baixado uma vez nesta máquina, que lê as respostas sem o texto sair dela.",
        false,
        |_| {},
    );
    ui.separator();
    let descricao =
        format!("Uma voz em português. Pequeno e rápido em qualquer computador. {TAMANHO}");
    linha(ui, "Piper", &descricao, false, |ui| {
        if modelo.instalado() {
            ui.add_enabled(false, egui::Button::new("Baixado"));
        } else if modelo.baixando() {
            ui.add_enabled(false, egui::Button::new("Baixando…"));
        } else if ui.button("Baixar").clicked() {
            modelo.baixar(ui.ctx());
        }
    });
    if let Some(erro) = modelo.erro() {
        ui.colored_label(ui.visuals().error_fg_color, erro);
    }
}

fn opcoes_nuvem(ui: &mut Ui, op: &mut LeituraVoz) {
    const MODELOS: [&str; 3] = [
        "Fish Audio: S3 Pro (free)",
        "HeyGen Voice Turbo (free)",
        "Fish Audio: S2.1 Pro Free (free)",
    ];
    ui.separator();
    linha(
        ui,
        "Modelo",
        "O modelo da OpenRouter que lê as respostas em voz alta.",
        false,
        |ui| {
            op.modelo = op.modelo.min(MODELOS.len() - 1);
            egui::ComboBox::from_id_salt("modelo_voz")
                .width(256.)
                .show_index(ui, &mut op.modelo, MODELOS.len(), |i| MODELOS[i]);
        },
    );
    ui.separator();
    linha(
        ui,
        "Voz",
        "Um valor vazio usa a voz padrão do provedor.",
        false,
        |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut op.voz)
                    .desired_width(246.)
                    .hint_text("Voz padrão"),
            );
        },
    );
}
