use super::terminal::Terminal;
use crate::atalhos::AcaoAtalho as A;
use eframe::egui::{self, Ui};
use std::path::Path;

#[derive(Debug, Default)]
struct Aba {
    paineis: Vec<Terminal>,
    ativo: usize,
    vertical: bool,
}

#[derive(Debug, Default)]
pub(in crate::tela) struct Terminais {
    abas: Vec<Aba>,
    atual: usize,
    focar: bool,
    confirmar: bool,
}

impl Terminais {
    fn nova(&mut self) {
        self.atual = self.abas.len();
        self.abas.push(Aba {
            paineis: vec![Terminal::default()],
            ..Aba::default()
        });
        self.focar = true;
    }

    pub(in crate::tela) fn preencher(&mut self, cmd: String) {
        if self.abas.is_empty() {
            self.nova();
        }
        let aba = &mut self.abas[self.atual];
        aba.paineis[aba.ativo].preencher(cmd);
        self.focar = true;
    }

    pub(in crate::tela) fn tem_foco(&self, ctx: &egui::Context) -> bool {
        self.abas
            .get(self.atual)
            .is_some_and(|aba| aba.paineis.iter().any(|p| p.tem_foco(ctx)))
    }

    pub(in crate::tela) fn focar(&mut self) {
        self.focar = true;
    }

    pub(in crate::tela) fn atalho(&mut self, acao: A) {
        if self.abas.is_empty() || self.confirmar {
            return;
        }
        let n = self.abas.len();
        match acao {
            A::TerminalAnterior => self.atual = (self.atual + n - 1) % n,
            A::TerminalSeguinte => self.atual = (self.atual + 1) % n,
            A::NovoTerminal => self.nova(),
            A::Dividir | A::DividirVertical => {
                let aba = &mut self.abas[self.atual];
                aba.vertical = acao == A::DividirVertical;
                aba.ativo += 1;
                aba.paineis.insert(aba.ativo, Terminal::default());
            }
            A::FecharTerminal => {
                self.confirmar = true;
                return;
            }
            _ => return,
        }
        self.focar = true;
    }

    fn fechar(&mut self) {
        let aba = &mut self.abas[self.atual];
        aba.paineis.remove(aba.ativo);
        if aba.paineis.is_empty() {
            self.abas.remove(self.atual);
            self.atual = self.atual.saturating_sub(1);
        } else {
            aba.ativo = aba.ativo.saturating_sub(1);
        }
    }

    pub(in crate::tela) fn desenhar(&mut self, ui: &mut Ui, pasta: &Path) -> bool {
        if self.abas.is_empty() {
            self.nova();
        }
        if self.confirmar {
            let modal = egui::Modal::new(ui.id().with("fechar_terminal")).show(ui.ctx(), |ui| {
                ui.strong("Fechar terminal?");
                ui.label("O processo deste terminal será encerrado.");
                ui.horizontal(|ui| {
                    if ui.button("Cancelar").clicked() {
                        self.confirmar = false;
                    }
                    if ui.button("Fechar terminal").clicked() {
                        self.fechar();
                        self.confirmar = false;
                    }
                });
            });
            if modal.should_close() {
                self.confirmar = false;
            }
            if !self.confirmar {
                self.focar = true;
            }
            if self.abas.is_empty() {
                return true;
            }
        }
        if self.abas.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                for i in 0..self.abas.len() {
                    if ui
                        .selectable_value(&mut self.atual, i, format!("Terminal {}", i + 1))
                        .clicked()
                    {
                        self.focar = true;
                    }
                }
            });
        }
        let aba = &mut self.abas[self.atual];
        let n = aba.paineis.len();
        let focar = std::mem::take(&mut self.focar);
        let mut desenhar = |ui: &mut Ui, i: usize, painel: &mut Terminal| {
            ui.push_id((self.atual, i), |ui| {
                painel.desenhar(ui, pasta, focar && aba.ativo == i);
                if painel.tem_foco(ui.ctx()) {
                    aba.ativo = i;
                }
            });
        };
        if aba.vertical && n > 1 {
            let altura = (ui.available_height() + ui.spacing().item_spacing.y)
                / f32::from(u16::try_from(n).unwrap_or(u16::MAX))
                - ui.spacing().item_spacing.y;
            for (i, p) in aba.paineis.iter_mut().enumerate() {
                ui.allocate_ui(egui::vec2(ui.available_width(), altura), |ui| {
                    desenhar(ui, i, p);
                });
            }
        } else {
            ui.columns(n, |cols| {
                for (i, p) in aba.paineis.iter_mut().enumerate() {
                    desenhar(&mut cols[i], i, p);
                }
            });
        }
        false
    }
}

#[test]
fn atalhos_alternam_abas_sem_perder_divisoes_e_pedem_confirmacao() {
    let mut t = Terminais::default();
    t.nova();
    t.atalho(A::Dividir);
    t.atalho(A::DividirVertical);
    t.atalho(A::NovoTerminal);
    assert_eq!(t.atual, 1);
    t.atalho(A::TerminalAnterior);
    assert_eq!(t.abas[t.atual].paineis.len(), 3);
    t.atalho(A::TerminalSeguinte);
    t.atalho(A::FecharTerminal);
    assert!(t.confirmar);
    assert_eq!(t.abas.len(), 2);
    t.fechar();
    assert_eq!(t.abas.len(), 1);
    assert_eq!(t.atual, 0);
}
