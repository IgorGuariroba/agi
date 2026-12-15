//! SVGs do lucide-static 1.91.0 e 0.468.0 com traço branco para receber a cor do tema.
//! A licença ISC e os créditos do Feather estão em assets/lucide/LICENSE.
use eframe::egui;

macro_rules! icones {
    ($($nome:ident => $arquivo:literal),+ $(,)?) => {
        #[derive(Clone, Copy)]
        pub(super) enum Icone { $($nome),+ }

        impl Icone {
            fn fonte(self) -> egui::ImageSource<'static> {
                match self {
                    $(Self::$nome => egui::include_image!(concat!("../../assets/lucide/", $arquivo, ".svg"))),+
                }
            }
        }

        #[test]
        fn todos_os_icones_renderizam_com_transparencia() {
            for dados in [$(include_bytes!(concat!("../../assets/lucide/", $arquivo, ".svg")).as_slice()),+] {
                let imagem = egui_extras::image::load_svg_bytes(dados, &Default::default()).expect("SVG válido");
                assert!(imagem.pixels.iter().any(|p| p.a() > 0 && p.r() == p.a()));
                assert!(imagem.pixels.iter().any(|p| p.a() == 0));
            }
        }
    };
}

icones! {
    Geral => "sliders-horizontal", Paleta => "palette", Mensagem => "message-square", Teclado => "keyboard", Snapshot => "scan-line", Plug => "plug", Agenda => "calendar-clock", Projetos => "panels-top-left", Rede => "network", Servidor => "server", Escudo => "shield-check", Manutencao => "wrench", Labs => "flask-conical", Info => "info",
    Mundo => "globe", Terminal => "terminal", Arquivos => "files", Diff => "file-diff", Link => "link", Dispositivo => "smartphone", Bot => "bot", Chat => "messages-square", Expandir => "maximize-2", Restaurar => "minimize-2", Mais => "plus", Resumo => "square-menu", Gaveta => "panel-bottom", Publicar => "cloud-upload", MaisOpcoes => "ellipsis", Zed => "zed", Gerenciador => "folder-closed",
    Lateral => "panel-left", FecharLateral => "panel-left-close",
    Ambiente => "panel-right", Configuracao => "settings",
    Baixar => "download", Atualizar => "refresh-cw", Nova => "square-pen", Pasta => "folder-open", PastaBusca => "folder-search",
    PastaFechada => "folder", PastaNova => "folder-plus",
    Busca => "search", Limpar => "x", Externo => "external-link", Subir => "arrow-up", Descer => "arrow-down",
    Voltar => "arrow-left", Avancar => "arrow-right",
    Check => "check", Relogio => "clock", Reabrir => "rotate-ccw",
    SetaBaixo => "chevron-down", SetaCima => "chevron-up", SetaDireita => "chevron-right",
    PullRequest => "git-pull-request", CirculoPonto => "circle-dot", Uso => "chart-no-axes-column",
    Copiar => "copy", Parar => "square", Excluir => "trash-2", Git => "git-branch",
    Computador => "monitor", PastaGit => "folder-git-2", Github => "github",
    SemProjeto => "square-dashed", Confirmado => "circle-check", SemEscudo => "shield-off",
    Chave => "key-round", Tocar => "play", Pausar => "pause",
    Responder => "reply", Ouvir => "volume-2",
    Microfone => "mic", Anexar => "paperclip",
}

impl Icone {
    pub(super) fn fonte_publica(self) -> egui::ImageSource<'static> {
        self.fonte()
    }

    pub(super) fn imagem(self, tamanho: f32) -> egui::Image<'static> {
        egui::Image::new(self.fonte()).fit_to_exact_size(egui::Vec2::splat(tamanho))
    }

    pub(super) fn mostrar(self, ui: &mut egui::Ui) {
        ui.add(self.imagem(15.).tint(ui.visuals().weak_text_color()));
    }

    pub(super) fn botao(self, ui: &mut egui::Ui, nome: &str) -> egui::Response {
        self.controle(ui, nome, true, false)
    }

    pub(super) fn controle(
        self,
        ui: &mut egui::Ui,
        nome: &str,
        habilitado: bool,
        selecionado: bool,
    ) -> egui::Response {
        let botao = egui::Button::image(self.imagem(16.))
            .image_tint_follows_text_color(true)
            .frame_when_inactive(false)
            .selected(selecionado)
            .min_size(egui::Vec2::splat(26.));
        let r = ui.add_enabled(habilitado, botao);
        super::visual::rotulo(&r, nome);
        r.on_hover_text(nome)
    }
}
