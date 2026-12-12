use agi_protocolo::Agente;
use eframe::egui::{self, Key, Modifiers};

type Favorito = (Option<Agente>, String);

fn listar(agente: Option<Agente>, favoritos: &[Favorito], busca: &str) -> Vec<String> {
    let mut nomes: Vec<_> = favoritos
        .iter()
        .filter(|(a, _)| *a == agente)
        .map(|(_, m)| m.clone())
        .collect();
    for (a, modelos) in [
        (Agente::Claude, ["sonnet", "opus", "haiku"]),
        (
            Agente::Codex,
            ["gpt-6.3-astra", "gpt-6.2-sol", "gpt-6-luna"],
        ),
    ] {
        if agente.is_none_or(|id| id == a) {
            for nome in modelos {
                if !nomes.iter().any(|m| m == nome) {
                    nomes.push(nome.into());
                }
            }
        }
    }
    let filtro = busca.trim().to_lowercase();
    nomes.retain(|m| m.to_lowercase().contains(&filtro));
    nomes
}

pub(super) fn seletor(
    ui: &mut egui::Ui,
    agente: Option<Agente>,
    modelo: &mut String,
    favoritos: &mut Vec<Favorito>,
) {
    let teclas = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5];
    let locais: Vec<_> = favoritos
        .iter()
        .filter(|(a, _)| *a == agente)
        .map(|(_, m)| m.clone())
        .collect();
    for (tecla, nome) in teclas.into_iter().zip(&locais) {
        if ui.input_mut(|i| i.consume_key(Modifiers::CTRL, tecla)) {
            modelo.clone_from(nome);
        }
    }
    let rotulo = ui.label("Modelo");
    ui.add(
        egui::TextEdit::singleline(modelo)
            .hint_text("padrão do agente")
            .desired_width(150.),
    )
    .labelled_by(rotulo.id);
    let atual = (agente, modelo.trim().to_owned());
    let favorito = favoritos.contains(&atual);
    if ui
        .add_enabled(
            !atual.1.is_empty() && (favorito || locais.len() < 5),
            egui::Button::new(if favorito { "★" } else { "☆" }),
        )
        .on_hover_text("Até cinco favoritos por agente · Ctrl+1 a Ctrl+5")
        .clicked()
    {
        if favorito {
            favoritos.retain(|f| f != &atual);
        } else {
            favoritos.push(atual);
        }
    }
    egui::ComboBox::from_id_salt("modelos")
        .selected_text("Buscar")
        .show_ui(ui, |ui| {
            let id = ui.id().with("busca");
            let mut busca = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
            ui.text_edit_singleline(&mut busca);
            ui.selectable_value(modelo, String::new(), "Padrão do agente");
            for nome in listar(agente, favoritos, &busca) {
                let label = locais
                    .iter()
                    .position(|m| m == &nome)
                    .map_or_else(|| nome.clone(), |i| format!("★ Ctrl+{} · {nome}", i + 1));
                if ui.selectable_value(modelo, nome, label).clicked() {
                    busca.clear();
                }
            }
            ui.data_mut(|d| d.insert_temp(id, busca));
        });
}

#[test]
fn favoritos_primeiro_sem_duplicatas_e_busca_por_agente() {
    let claude = Some(Agente::Claude);
    let favoritos = [(claude, "opus".into()), (claude, "local".into())];
    assert_eq!(
        listar(claude, &favoritos, ""),
        ["opus", "local", "sonnet", "haiku"]
    );
    assert_eq!(listar(claude, &favoritos, " OP "), ["opus"]);
    assert_eq!(
        listar(Some(Agente::Codex), &favoritos, "local"),
        [] as [std::string::String; 0]
    );
}

#[test]
fn edicoes_exigem_escolha_por_thread() {
    use agi_protocolo::{Comando, PerfilPermissao};
    let mut estado = crate::estado::EstadoApp::new();
    let id = estado.criar_thread_local(None);
    let t = estado.threads.get_mut(&id).expect("thread");
    t.perfil = PerfilPermissao::PermitirEdicoes;
    t.modelo = "opus".into();
    let cmd = estado.preparar_envio_configurado(Some(id), "teste", Some("opus".into()), None);
    assert!(matches!(cmd, Some(Comando::EnviarNoProjeto { destino, .. })
        if destino.perfil == PerfilPermissao::PermitirEdicoes));
    estado.criar_thread_local(None);
    let nova = estado.thread_ativa().expect("nova");
    assert_eq!(nova.perfil, PerfilPermissao::Supervisionado);
    assert_eq!(nova.modelo, "");
}
