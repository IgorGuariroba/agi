use super::{AppUi, EstadoApp, SituacaoThread, ThreadId, TransporteDaemon, egui};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

#[derive(Default, Debug)]
pub(super) struct Organizacao {
    preferencias: Option<(std::path::PathBuf, Preferencias)>,
    adiadas: HashSet<ThreadId>,
    inicios: HashMap<ThreadId, (u64, Instant)>,
    atividade: HashMap<ThreadId, (u64, Instant)>,
}

impl Organizacao {
    pub(super) fn atualizar(&mut self, ctx: &egui::Context, app: &EstadoApp) {
        let agora = Instant::now();
        for t in app.threads.values() {
            let seq = t.ultima_atividade_seq.0;
            let ultima = self.atividade.entry(t.id.clone()).or_insert((seq, agora));
            if ultima.0 != seq {
                *ultima = (seq, agora);
            }
            if let Some(turno) = t.turnos.last().filter(|_| t.turno_em_andamento()) {
                let inicio = self
                    .inicios
                    .entry(t.id.clone())
                    .or_insert((turno.numero, agora));
                if inicio.0 != turno.numero {
                    *inicio = (turno.numero, agora);
                }
            } else {
                self.inicios.remove(&t.id);
            }
        }
        if !self.inicios.is_empty() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
    pub(super) fn duracao(&self, id: &ThreadId) -> Option<u64> {
        self.inicios
            .get(id)
            .map(|(_, hora)| hora.elapsed().as_secs())
    }
}

impl<T: TransporteDaemon> AppUi<T> {
    pub(super) fn desenhar_lista_threads(&mut self, ui: &mut egui::Ui) {
        let mut grupos: [Vec<_>; 5] = Default::default();
        for id in self.estado.threads_filtradas() {
            let t = &self.estado.threads[&id];
            let grupo = if self.organizacao.adiadas.contains(&id) {
                3
            } else if t.turno_em_andamento()
                || t.total_aprovacoes_pendentes() > 0
                || t.envio.is_some()
            {
                0
            } else if !t.rascunho.is_empty() || !t.imagens.is_empty() || t.turnos.is_empty() {
                1
            } else if t.situacao() == SituacaoThread::Concluida {
                4
            } else {
                2
            };
            grupos[grupo].push(id);
        }
        egui::ScrollArea::vertical()
            .id_salt("lista_threads")
            .show(ui, |ui| {
                if grupos.iter().all(Vec::is_empty) {
                    ui.weak("Nenhuma thread encontrada");
                }
                for (nome, ids) in [
                    "Trabalhando",
                    "Rascunhos",
                    "Outras",
                    "Adiadas",
                    "Concluídas",
                ]
                .into_iter()
                .zip(grupos)
                {
                    if ids.is_empty() {
                        continue;
                    }
                    egui::CollapsingHeader::new(format!("{nome} ({})", ids.len()))
                        .id_salt(nome)
                        .default_open(true)
                        .show(ui, |ui| {
                            for id in ids {
                                ui.push_id(&id.0, |ui| self.cartao(ui, &id));
                            }
                        });
                }
            });
    }

    fn cartao(&mut self, ui: &mut egui::Ui, id: &ThreadId) {
        let t = &self.estado.threads[id];
        let ativa = self.estado.thread_ativa.as_ref() == Some(id);
        let titulo = if t.turnos.is_empty() && !t.rascunho.trim().is_empty() {
            t.rascunho.trim().chars().take(40).collect()
        } else {
            t.titulo_exibido()
        };
        ui.horizontal_wrapped(|ui| {
            ui.small(self.estado.nome_projeto(&t.projeto));
            if let Some(a) = t.agente.or_else(|| t.turnos.last()?.agente) {
                ui.weak(format!("· {a:?}"));
            }
            if let Some(seg) = self.organizacao.duracao(id) {
                ui.small(format!("· {seg}s"));
            } else if let Some((_, hora)) = self.organizacao.atividade.get(id) {
                let minutos = hora.elapsed().as_secs() / 60;
                if minutos > 0 {
                    ui.small(format!("· {minutos}min"));
                }
            }
        });
        let selecionar = ui.selectable_label(ativa, titulo).clicked();
        ui.horizontal_wrapped(|ui| {
            ui.small(t.situacao().rotulo());
            let n = t.total_aprovacoes_pendentes();
            if n > 0 {
                ui.strong(format!("· {n} pend."));
            }
            let adiada = self.organizacao.adiadas.contains(id);
            if ui
                .small_button(if adiada { "Retomar" } else { "Adiar" })
                .on_hover_text("Organiza a lista sem interromper o agente")
                .clicked()
            {
                if adiada {
                    self.organizacao.adiadas.remove(id);
                } else {
                    self.organizacao.adiadas.insert(id.clone());
                }
            }
        });
        ui.add_space(6.);
        if selecionar {
            self.estado.selecionar_thread(id);
        }
    }
}

#[derive(Default, Debug, serde::Deserialize, serde::Serialize)]
struct Preferencias {
    adiadas: HashSet<ThreadId>,
    favoritos: Vec<(Option<agi_protocolo::Agente>, String)>,
}

impl Organizacao {
    pub(super) fn carregar(
        &mut self,
        caminho: std::path::PathBuf,
        app: &mut EstadoApp,
    ) -> std::io::Result<()> {
        let prefs: Preferencias = match std::fs::read(&caminho) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Preferencias::default(),
            Err(e) => return Err(e),
        };
        self.adiadas.clone_from(&prefs.adiadas);
        app.favoritos.clone_from(&prefs.favoritos);
        self.preferencias = Some((caminho, prefs));
        Ok(())
    }

    pub(super) fn salvar(&mut self, app: &EstadoApp) -> std::io::Result<()> {
        let Some((caminho, prefs)) = &mut self.preferencias else {
            return Ok(());
        };
        if self.adiadas == prefs.adiadas && app.favoritos == prefs.favoritos {
            return Ok(());
        }
        prefs.adiadas.clone_from(&self.adiadas);
        prefs.favoritos.clone_from(&app.favoritos);
        let dir = caminho.parent().unwrap_or(std::path::Path::new("."));
        std::fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut temp, prefs)?;
        temp.persist(caminho)?;
        Ok(())
    }
}
