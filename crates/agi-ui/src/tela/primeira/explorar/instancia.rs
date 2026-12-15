//! Regras puras do "Adicionar Provedor": drivers, ids de instância e a gravação em `agentes.json`.

use std::collections::BTreeMap;
use std::path::Path;

use super::super::super::agentes::{self, Instancia};

/// Driver de uma instância: id interno (o que vai para `driver` no `agentes.json`) e nome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Driver {
    pub id: &'static str,
    pub nome: &'static str,
}

pub(super) const GROK: Driver = Driver {
    id: "cursor",
    nome: "Grok Build",
};
pub(super) const PI: Driver = Driver {
    id: "pi",
    nome: "Pi",
};
pub(super) const CODEX: Driver = Driver {
    id: "codex",
    nome: "Codex",
};
/// Agente do Registro ACP (npx, binary ou uvx) e o "Comando ACP local".
pub(super) const ACP: Driver = Driver {
    id: "acpRegistry",
    nome: "ACP Registry",
};

/// Driver de um Provedor nativo da grade, pelo nome que a grade mostra.
pub(super) fn do_nome(nome: &str) -> Option<Driver> {
    let (id, nome) = match nome {
        "Codex" => return Some(CODEX),
        "Pi" => return Some(PI),
        "Grok Build" => return Some(GROK),
        "Claude" => ("claudeAgent", "Claude"),
        "OpenCode" => ("opencode", "OpenCode"),
        "Antigravity" => ("antigravity", "Antigravity"),
        "Muse Code" => ("muse", "Muse Code"),
        "fx" => ("fx", "fx"),
        "Kiro" => ("kiro", "Kiro"),
        _ => return None,
    };
    Some(Driver { id, nome })
}

/// Id válido: letras ASCII, dígitos, `-` e `_`, sem vazio.
pub(super) fn id_valido(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// `base`, ou o primeiro `base_N` (N a partir de 2) que `ocupado` não reconhece.
pub(super) fn livre(base: &str, ocupado: impl Fn(&str) -> bool) -> String {
    if !ocupado(base) {
        return base.to_owned();
    }
    let mut n = 2_u32;
    loop {
        let candidato = format!("{base}_{n}");
        if !ocupado(&candidato) {
            return candidato;
        }
        n += 1;
    }
}

/// Grava a instância `id` em `arquivo`, relendo o arquivo para preservar o resto.
pub(super) fn gravar(arquivo: &Path, id: &str, instancia: Instancia) -> std::io::Result<()> {
    let mut dados = agentes::ler(arquivo);
    dados.instancias.insert(id.to_owned(), instancia);
    agentes::gravar(arquivo, &dados)
}

/// Monta a instância a partir dos campos de texto preenchidos (vazios não entram em `config`).
pub(super) fn montar(driver: Driver, nome: &str, cor: &str, campos: &[(&str, &str)]) -> Instancia {
    let mut config = BTreeMap::new();
    for (chave, valor) in campos {
        let valor = valor.trim();
        if !valor.is_empty() {
            config.insert((*chave).to_owned(), serde_json::Value::from(valor));
        }
    }
    Instancia {
        driver: driver.id.to_owned(),
        nome_exibicao: nome.trim().to_owned(),
        ativo: true,
        cor: Some(cor.trim().to_owned()).filter(|c| !c.is_empty()),
        config,
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn id_aceita_letras_digitos_hifen_e_sublinhado() {
        assert!(id_valido("cursor"));
        assert!(id_valido("acpRegistry_nova-2"));
        assert!(!id_valido(""));
        assert!(!id_valido("com espaco"));
        assert!(!id_valido("ponto.nao"));
        assert!(!id_valido("ação"));
    }

    #[test]
    fn livre_pega_o_primeiro_sufixo_livre() {
        let ocupados = ["codex", "codex_2"];
        assert_eq!(livre("codex", |c| ocupados.contains(&c)), "codex_3");
        assert_eq!(livre("pi", |c| ocupados.contains(&c)), "pi");
    }

    #[test]
    fn montar_descarta_campos_vazios() {
        let i = montar(
            PI,
            " Pi ",
            "",
            &[("binaryPath", "/bin/pi"), ("launchArgs", "  ")],
        );
        assert_eq!(i.driver, "pi");
        assert_eq!(i.nome_exibicao, "Pi");
        assert_eq!(i.cor, None);
        assert_eq!(i.config.len(), 1);
        assert_eq!(i.config["binaryPath"], "/bin/pi");
    }

    #[test]
    fn gravar_preserva_instancias_e_campos_antigos() {
        let pasta = tempfile::tempdir().unwrap();
        let arquivo = pasta.path().join("agentes.json");
        std::fs::write(
            &arquivo,
            r#"{"ativados":["Pi"],"provedores":{"Pi":{"nome":"Meu Pi"}}}"#,
        )
        .unwrap();
        gravar(
            &arquivo,
            "pi",
            montar(PI, "Pi", "", &[("binaryPath", "/bin/pi")]),
        )
        .unwrap();
        let lido = agentes::ler(&arquivo);
        assert_eq!(lido.ativados, ["Pi"]);
        assert_eq!(lido.provedores["Pi"].nome.as_deref(), Some("Meu Pi"));
        assert_eq!(lido.instancias["pi"].driver, "pi");
        assert!(lido.instancias["pi"].ativo);
    }
}
