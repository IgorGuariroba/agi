//! Verifica chamadas diretas em funções e blocos async do daemon.
//! Complementa o Clippy. Não expande macros nem infere tipos ou chamadas indiretas.
use std::{collections::HashMap, path::Path};
use syn::{
    Expr, Item, UseTree,
    visit::{self, Visit},
};

#[derive(Default)]
struct Auditor {
    assincrono: bool,
    nomes: HashMap<String, String>,
    falhas: Vec<String>,
}

impl Auditor {
    fn importar(&mut self, prefixo: &str, arvore: &UseTree) {
        match arvore {
            UseTree::Path(p) => self.importar(&format!("{prefixo}{}::", p.ident), &p.tree),
            UseTree::Group(g) => {
                for item in &g.items {
                    self.importar(prefixo, item);
                }
            }
            UseTree::Name(n) => {
                self.nomes
                    .insert(n.ident.to_string(), format!("{prefixo}{}", n.ident));
            }
            UseTree::Rename(r) => {
                self.nomes
                    .insert(r.rename.to_string(), format!("{prefixo}{}", r.ident));
            }
            UseTree::Glob(_) => {}
        }
    }

    fn caminho(&self, p: &syn::Path) -> String {
        let mut partes = p.segments.iter().map(|s| s.ident.to_string());
        let raiz = partes.next().unwrap_or_default();
        let mut nome = self.nomes.get(&raiz).cloned().unwrap_or(raiz);
        for parte in partes {
            nome.push_str("::");
            nome.push_str(&parte);
        }
        nome
    }

    fn em_contexto(&mut self, assincrono: bool, visitar: impl FnOnce(&mut Self)) {
        let anterior = std::mem::replace(&mut self.assincrono, assincrono);
        visitar(self);
        self.assincrono = anterior;
    }

    fn registrar(&mut self, span: proc_macro2::Span, nome: &str) {
        self.falhas
            .push(format!("linha {}: {nome}", span.start().line));
    }
}

impl<'a> Visit<'a> for Auditor {
    fn visit_file(&mut self, arquivo: &'a syn::File) {
        for item in &arquivo.items {
            if let Item::Use(u) = item {
                self.importar("", &u.tree);
            }
        }
        visit::visit_file(self, arquivo);
    }

    fn visit_item_mod(&mut self, modulo: &'a syn::ItemMod) {
        if !modulo.attrs.iter().any(|a| {
            a.path().is_ident("cfg") && a.parse_args::<syn::Ident>().is_ok_and(|id| id == "test")
        }) {
            visit::visit_item_mod(self, modulo);
        }
    }

    fn visit_item_fn(&mut self, f: &'a syn::ItemFn) {
        self.em_contexto(f.sig.asyncness.is_some(), |v| v.visit_block(&f.block));
    }

    fn visit_impl_item_fn(&mut self, f: &'a syn::ImplItemFn) {
        self.em_contexto(f.sig.asyncness.is_some(), |v| v.visit_block(&f.block));
    }

    fn visit_expr_async(&mut self, e: &'a syn::ExprAsync) {
        self.em_contexto(true, |v| v.visit_block(&e.block));
    }

    fn visit_expr_call(&mut self, e: &'a syn::ExprCall) {
        if let Expr::Path(p) = &*e.func {
            let nome = self.caminho(&p.path);
            if matches!(
                nome.as_str(),
                "tokio::task::spawn_blocking" | "std::thread::spawn"
            ) {
                for arg in &e.args {
                    self.em_contexto(self.assincrono && !matches!(arg, Expr::Closure(_)), |v| {
                        v.visit_expr(arg);
                    });
                }
                return;
            }
            if self.assincrono
                && (nome.starts_with("std::fs::")
                    || nome.starts_with("std::net::")
                    || nome.starts_with("std::os::unix::net::")
                    || nome.starts_with("rusqlite::Connection::")
                    || nome.starts_with("std::process::Command::")
                    || matches!(
                        nome.as_str(),
                        "std::thread::sleep" | "std::thread::park_timeout"
                    )
                    || nome.contains("Diario::abrir"))
            {
                self.registrar(p.path.segments[0].ident.span(), &nome);
            }
        }
        visit::visit_expr_call(self, e);
    }

    fn visit_expr_method_call(&mut self, e: &'a syn::ExprMethodCall) {
        let nome = e.method.to_string();
        if self.assincrono
            && matches!(
                nome.as_str(),
                "blocking_lock"
                    | "blocking_recv"
                    | "blocking_send"
                    | "recv_timeout"
                    | "canonicalize"
                    | "read_dir"
                    | "try_exists"
                    | "exists"
            )
        {
            self.registrar(e.method.span(), &nome);
        }
        visit::visit_expr_method_call(self, e);
    }
}

fn auditar(fonte: &str) -> syn::Result<Vec<String>> {
    let mut auditor = Auditor::default();
    auditor.visit_file(&syn::parse_file(fonte)?);
    Ok(auditor.falhas)
}

fn verificar(dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    for entrada in std::fs::read_dir(dir)? {
        let arquivo = entrada?.path();
        if arquivo.is_dir() {
            verificar(&arquivo)?;
        } else if arquivo.extension().is_some_and(|ext| ext == "rs") {
            let erros = auditar(&std::fs::read_to_string(&arquivo)?)?;
            assert!(
                erros.is_empty(),
                "{}: use API async ou spawn_blocking: {erros:?}",
                arquivo.display()
            );
        }
    }
    Ok(())
}

#[test]
fn daemon_sem_chamadas_bloqueantes_em_async() -> Result<(), Box<dyn std::error::Error>> {
    verificar(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"))
}

#[test]
fn distingue_executor_de_trabalho_bloqueante() -> syn::Result<()> {
    let erros = auditar(
        r"
        use std::{fs, thread::sleep as pausa};
        use tokio::task::spawn_blocking;
        fn ok() { fs::read(p); }
        async fn tarefa() {
            pausa(d);
            spawn_blocking(|| fs::read(p)).await;
            tokio::fs::read(p).await;
            async { std::process::Command::new(cmd); };
        }
        impl Exemplo { async fn ler() { fs::read(p); rx.blocking_recv(); } }
    ",
    )?;
    assert_eq!(erros.len(), 4, "{erros:?}");
    Ok(())
}
