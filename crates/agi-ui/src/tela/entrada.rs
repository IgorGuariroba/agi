//! Entrada do compositor: ditado pelo Superwhisper, escolha de anexos e Thread de destino.

use super::{EstadoApp, Icone, ThreadId, egui};
use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};
use tempfile::TempPath;

#[derive(Debug)]
struct Gravacao {
    filho: Child,
    arquivo: TempPath,
    inicio: Instant,
    destino: ThreadId,
}

impl Drop for Gravacao {
    fn drop(&mut self) {
        let _ = self.filho.kill();
        let _ = self.filho.wait();
    }
}

impl Gravacao {
    fn iniciar(destino: ThreadId) -> Result<Self, String> {
        let arquivo = tempfile::Builder::new()
            .suffix(".wav")
            .tempfile()
            .map_err(|e| e.to_string())?
            .into_temp_path();
        let filho = Command::new("pw-record")
            .args(["--rate=16000", "--channels=1", "--format=s16"])
            .arg(&arquivo)
            .stdin(Stdio::null())
            .spawn()
            .map_err(|e| format!("Não foi possível abrir o microfone com pw-record: {e}"))?;
        Ok(Self {
            filho,
            arquivo,
            inicio: Instant::now(),
            destino,
        })
    }

    fn finalizar(mut self) -> Result<String, String> {
        let sinal = Command::new("kill")
            .arg("-INT")
            .arg(self.filho.id().to_string())
            .status()
            .map_err(|e| e.to_string())?;
        if !sinal.success() {
            return Err("Não foi possível concluir a gravação.".into());
        }
        for _ in 0..50 {
            if self.filho.try_wait().map_err(|e| e.to_string())?.is_some() {
                return transcrever(&self.arquivo);
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        Err("O microfone não respondeu.".into())
    }
}

fn superwhisper(acao: &str, arquivo: Option<&Path>) -> Result<serde_json::Value, String> {
    let saida = Command::new("timeout")
        .args(["15", "superwhisper", acao])
        .args(arquivo)
        .output()
        .map_err(|e| format!("Erro ao chamar o Superwhisper: {e}"))?;
    if !saida.status.success() {
        return Err(format!(
            "Confira a instalação e o estado do Superwhisper. {}",
            String::from_utf8_lossy(&saida.stderr).trim()
        ));
    }
    serde_json::from_slice(&saida.stdout)
        .map_err(|e| format!("Resposta inválida do Superwhisper: {e}"))
}

fn resultado(valor: &serde_json::Value, sessao: u64) -> Option<Result<String, String>> {
    if valor["session_id"].as_u64() != Some(sessao) {
        return None;
    }
    if let Some(erro) = valor["error"].as_str() {
        return Some(Err(erro.to_owned()));
    }
    let texto = valor["text"].as_str()?.trim();
    Some(if texto.is_empty() {
        Err("Nenhuma fala reconhecida.".into())
    } else {
        Ok(texto.to_owned())
    })
}

fn transcrever(arquivo: &Path) -> Result<String, String> {
    let resposta = superwhisper("transcribe", Some(arquivo))?;
    let sessao = resposta["session_id"]
        .as_u64()
        .ok_or("O Superwhisper não iniciou a transcrição. Confira se está disponível.")?;
    let inicio = Instant::now();
    while inicio.elapsed() < Duration::from_secs(120) {
        std::thread::sleep(Duration::from_millis(450));
        if let Some(texto) = resultado(&superwhisper("read", None)?, sessao) {
            return texto;
        }
    }
    Err("Tempo esgotado ao transcrever a gravação.".into())
}

fn escolher() -> Result<Vec<PathBuf>, String> {
    let saida = Command::new("zenity")
        .args([
            "--file-selection",
            "--multiple",
            "--separator=\u{1f}",
            "--title=Anexar arquivos",
        ])
        .output()
        .map_err(|e| format!("Instale o Zenity ou arraste os arquivos até o AGI. {e}"))?;
    if saida.status.code() == Some(1) {
        return Ok(vec![]);
    }
    if !saida.status.success() {
        return Err("Falha ao abrir o seletor de arquivos.".into());
    }
    let nomes =
        String::from_utf8(saida.stdout).map_err(|_| "Nome de arquivo incompatível com UTF-8.")?;
    Ok(nomes
        .strip_suffix('\n')
        .unwrap_or(&nomes)
        .split('\u{1f}')
        .map(PathBuf::from)
        .collect())
}

fn destino(app: &mut EstadoApp) -> ThreadId {
    app.thread_ativa
        .clone()
        .unwrap_or_else(|| app.criar_thread_local(None))
}

fn anexar(app: &mut EstadoApp, id: &ThreadId, arquivos: Vec<PathBuf>) {
    for caminho in arquivos {
        if !caminho.is_absolute() || caminho.to_str().is_none() || !caminho.is_file() {
            app.registrar_aviso(format!("Arquivo indisponível: {}", caminho.display()));
            continue;
        }
        if let Some(t) = app.threads.get_mut(id)
            && !t.anexos.contains(&caminho)
        {
            if t.anexos.len() >= agi_protocolo::anexo::MAX_ANEXOS {
                app.registrar_aviso("O limite é de 16 anexos por pedido.");
                break;
            }
            t.anexos.push(caminho);
        }
    }
}

pub fn pedido(app: &EstadoApp) -> Result<(String, Vec<agi_protocolo::Anexo>), String> {
    use agi_protocolo::anexo::{Anexo, MAX_ARQUIVO, MAX_TOTAL};
    use std::io::Read;
    let Some(t) = app.thread_ativa() else {
        return Ok((app.rascunho_inicial.clone(), vec![]));
    };
    let mut anexos = Vec::new();
    let mut total = 0;
    for arquivo in &t.anexos {
        let nome = arquivo
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("Nome de arquivo inválido.")?;
        if !arquivo.is_file() {
            return Err(format!("Remova ou substitua o arquivo ausente: {nome}"));
        }
        let mut bytes = Vec::new();
        std::fs::File::open(arquivo)
            .and_then(|f| f.take(MAX_ARQUIVO as u64 + 1).read_to_end(&mut bytes))
            .map_err(|e| format!("{nome}: {e}"))?;
        total += bytes.len();
        if total > MAX_TOTAL {
            return Err("Os anexos excedem 8 MiB por pedido.".into());
        }
        anexos.push(Anexo::novo(nome.to_owned(), &bytes)?);
    }
    agi_protocolo::anexo::validar_agente(t.agente, &anexos)?;
    Ok((t.rascunho.clone(), anexos))
}

#[derive(Debug)]
struct Tarefa<T> {
    id: ThreadId,
    rx: Receiver<Result<T, String>>,
}
impl<T: Send + 'static> Tarefa<T> {
    fn iniciar(
        ctx: &egui::Context,
        id: ThreadId,
        f: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
        Self { id, rx }
    }
    fn receber(
        slot: &mut Option<Self>,
        app: &mut EstadoApp,
        aplicar: impl FnOnce(&mut EstadoApp, &ThreadId, T),
    ) {
        let Some(t) = slot else { return };
        match t.rx.try_recv() {
            Ok(Ok(v)) => aplicar(app, &t.id, v),
            Ok(Err(e)) => app.registrar_aviso(e),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => app.registrar_aviso("Operação interrompida."),
        }
        *slot = None;
    }
}

#[derive(Debug, Default)]
pub(super) struct Entrada {
    gravacao: Option<Gravacao>,
    transcricao: Option<Tarefa<String>>,
    seletor: Option<Tarefa<Vec<PathBuf>>>,
}
impl Entrada {
    pub fn atualizar(&mut self, ctx: &egui::Context, app: &mut EstadoApp) {
        Tarefa::receber(&mut self.seletor, app, anexar);
        Tarefa::receber(&mut self.transcricao, app, |app, id, texto| {
            if let Some(t) = app.threads.get_mut(id) {
                if let Some(a) = t
                    .aprovacao_pendente_ativa()
                    .filter(|a| a.ferramenta == "requestUserInput")
                    && super::perguntas::ditado(ctx, a, &texto)
                {
                    return;
                }
                if !t.rascunho.is_empty() && !t.rascunho.ends_with(char::is_whitespace) {
                    t.rascunho.push(' ');
                }
                t.rascunho.push_str(&texto);
            }
        });
        let arquivos: Vec<_> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !arquivos.is_empty() {
            let id = destino(app);
            anexar(app, &id, arquivos);
            ctx.request_repaint();
        }
        if let Some(g) = &mut self.gravacao {
            ctx.request_repaint_after(Duration::from_millis(250));
            if !matches!(g.filho.try_wait(), Ok(None)) {
                self.gravacao = None;
                app.registrar_aviso("Não foi possível gravar. Confira o microfone e o PipeWire.");
            } else if g.inicio.elapsed().as_secs() >= 300 {
                self.parar(ctx);
            }
        }
    }
    fn parar(&mut self, ctx: &egui::Context) {
        if let Some(g) = self.gravacao.take() {
            self.transcricao = Some(Tarefa::iniciar(ctx, g.destino.clone(), move || {
                g.finalizar()
            }));
        }
    }
    pub fn controles(&mut self, ui: &mut egui::Ui, app: &mut EstadoApp) {
        if let Some(g) = &self.gravacao {
            let s = g.inicio.elapsed().as_secs();
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Gravando {:02}:{:02}", s / 60, s % 60),
            );
            if Icone::Parar.botao(ui, "Parar e transcrever").clicked() {
                self.parar(ui.ctx());
            }
            if Icone::Limpar.botao(ui, "Descartar gravação").clicked() {
                self.gravacao = None;
            }
        } else if self.transcricao.is_some() {
            ui.spinner();
            ui.weak("Transcrevendo…");
        } else if Icone::Microfone
            .botao(
                ui,
                "Ditar com Superwhisper (usa o modo local ou nuvem configurado)",
            )
            .clicked()
        {
            match Gravacao::iniciar(destino(app)) {
                Ok(g) => self.gravacao = Some(g),
                Err(e) => app.registrar_aviso(e),
            }
        }
    }
    pub fn clipe(&mut self, ui: &mut egui::Ui, app: &mut EstadoApp) {
        if Icone::Anexar
            .controle(ui, "Anexar arquivos", self.seletor.is_none(), false)
            .clicked()
        {
            self.seletor = Some(Tarefa::iniciar(ui.ctx(), destino(app), escolher));
        }
    }
}

pub fn listar(ui: &mut egui::Ui, app: &mut EstadoApp) {
    let Some(t) = app
        .thread_ativa
        .as_ref()
        .and_then(|id| app.threads.get_mut(id))
    else {
        return;
    };
    if t.anexos.is_empty() {
        return;
    }
    ui.weak("O conteúdo dos anexos será enviado ao provedor.");
    let mut remover = None;
    egui::ScrollArea::horizontal()
        .id_salt("anexos")
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for (i, p) in t.anexos.iter().enumerate() {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        let nome = p.file_name().unwrap_or_default().to_string_lossy();
                        if !super::midia::miniatura(ui, p, 62.) {
                            ui.label(nome.as_ref())
                                .on_hover_text(p.display().to_string());
                        }
                        if Icone::Limpar
                            .botao(ui, &format!("Remover {nome}"))
                            .clicked()
                        {
                            remover = Some(i);
                        }
                    });
                }
            });
        });
    if let Some(i) = remover {
        t.anexos.remove(i);
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    #[test]
    fn transcricao_fica_na_conversa_original() {
        let mut app = EstadoApp::new();
        let id = destino(&mut app);
        app.threads.get_mut(&id).expect("thread").rascunho = "Antes".into();
        let outra = app.criar_thread_local(None);
        let (tx, rx) = mpsc::channel();
        let mut entrada = Entrada {
            transcricao: Some(Tarefa { id: id.clone(), rx }),
            ..Default::default()
        };
        tx.send(Ok("depois".into())).expect("enviar");
        entrada.atualizar(&egui::Context::default(), &mut app);
        assert_eq!(app.threads[&id].rascunho, "Antes depois");
        assert_eq!(app.threads[&outra].rascunho, "");
    }

    #[test]
    fn ignora_outras_sessoes_e_reporta_falhas() {
        let v = serde_json::json!({"session_id":7,"text":" teste "});
        assert_eq!(resultado(&v, 8), None);
        assert_eq!(resultado(&v, 7), Some(Ok("teste".into())));
        assert_eq!(
            resultado(&serde_json::json!({"session_id":7,"error":"falha"}), 7),
            Some(Err("falha".into()))
        );
    }
}

#[test]
#[ignore = "requer um WAV mono 16 kHz e Superwhisper configurado"]
fn transcreve_amostra_local() {
    let caminho = std::env::var_os("AGI_AMOSTRA_WAV").expect("defina AGI_AMOSTRA_WAV");
    let texto = transcrever(Path::new(&caminho)).expect("transcrição");
    assert_ne!(texto.trim(), "");
}

#[test]
fn fila_preserva_conteudo_apos_remover_original_e_reiniciar() {
    use crate::filas::ArquivoFilas;
    let dir = tempfile::tempdir().expect("pasta");
    let caminho = dir.path().join("foto.png");
    let fila = dir.path().join("fila.json");
    std::fs::write(&caminho, b"\x89PNG\r\n\x1a\n").expect("imagem");
    let mut app = EstadoApp::new();
    let id = destino(&mut app);
    anexar(&mut app, &id, vec![caminho.clone()]);
    let (texto, anexos) = pedido(&app).expect("carrega");
    app.threads.get_mut(&id).expect("thread").fila_pausada = true;
    app.preparar_envio_com_anexos(Some(id.clone()), &texto, None, None, anexos);
    std::fs::remove_file(caminho).expect("remove");
    ArquivoFilas::novo(fila.clone())
        .salvar_se_mudou(&app)
        .expect("salva");
    let mut restaurado = EstadoApp::new();
    ArquivoFilas::novo(fila)
        .restaurar(&mut restaurado)
        .expect("restaura");
    restaurado
        .threads
        .get_mut(&id)
        .expect("thread")
        .fila_pausada = false;
    let cmd = restaurado.proximo_da_fila(&id).expect("pedido");
    assert!(
        matches!(cmd,agi_protocolo::Comando::EnviarMultimodal{anexos,..} if anexos[0].dados.as_ref()=="iVBORw0KGgo=")
    );
}
