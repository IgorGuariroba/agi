//! Preferências de novas Threads. Uma substituição só altera os campos definidos.
use crate::atalhos::{AcaoAtalho, ErroAtalho, MapaAtalhos};
use agi_protocolo::{Agente, Esforco, Permissao};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::{
    io,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Escolha {
    pub agente: Agente,
    pub modelo: String,
    pub esforco: Esforco,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Escopo {
    pub projeto: Option<String>,
    pub ambiente: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Ajustes {
    pub escopo: Escopo,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub atalhos: BTreeMap<AcaoAtalho, String>,
    pub gerador: Option<Escolha>,
    pub sugerir: Option<bool>,
    pub principal: Option<Escolha>,
    pub alternativo: Option<Escolha>,
    pub permissao: Option<Permissao>,
    pub pasta: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct Padroes {
    pub gerador: Escolha,
    pub sugerir: bool,
    pub principal: Escolha,
    pub alternativo: Escolha,
    pub permissao: Permissao,
    pub pasta: String,
    atalhos: BTreeMap<AcaoAtalho, String>,
}

impl Default for Padroes {
    fn default() -> Self {
        Self {
            gerador: Escolha {
                agente: Agente::Codex,
                modelo: "gpt-6-luna".into(),
                esforco: Esforco::Low,
            },
            sugerir: false,
            principal: Escolha {
                agente: Agente::Claude,
                modelo: "haiku".into(),
                esforco: Esforco::Medium,
            },
            alternativo: Escolha {
                agente: Agente::Codex,
                modelo: "gpt-6-luna".into(),
                esforco: Esforco::Medium,
            },
            permissao: Permissao::Padrao,
            pasta: String::new(),
            atalhos: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Preferencias {
    pub ambiente: String,
    arquivo: Option<PathBuf>,
    regras: Vec<Ajustes>,
    pub erro: Option<String>,
}

impl Preferencias {
    pub fn carregar(atalhos: Option<&Path>, ambiente: String) -> Self {
        let arquivo = atalhos.map(|p| p.with_file_name("threads.json"));
        let mut prefs = Self {
            ambiente,
            arquivo,
            ..Self::default()
        };
        if let Some(p) = &prefs.arquivo {
            match std::fs::read(p)
                .and_then(|dados| serde_json::from_slice(&dados).map_err(io::Error::other))
            {
                Ok(regras) => prefs.regras = regras,
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => {
                    prefs.erro = Some(format!("Não foi possível carregar {}. {e}", p.display()));
                }
            }
        }
        prefs
    }
    pub fn ajustes(&self, escopo: &Escopo) -> Ajustes {
        self.regras
            .iter()
            .find(|r| &r.escopo == escopo)
            .cloned()
            .unwrap_or_else(|| Ajustes {
                escopo: escopo.clone(),
                ..Ajustes::default()
            })
    }
    pub fn resolver(&self, escopo: &Escopo) -> Padroes {
        let mut padroes = Padroes::default();
        for (projeto, ambiente) in [(false, false), (false, true), (true, false), (true, true)] {
            for regra in &self.regras {
                let e = &regra.escopo;
                if e.projeto.is_some() != projeto
                    || e.ambiente.is_some() != ambiente
                    || (projeto && e.projeto != escopo.projeto)
                    || (ambiente && e.ambiente != escopo.ambiente)
                {
                    continue;
                }
                if let Some(v) = &regra.gerador {
                    padroes.gerador.clone_from(v);
                }
                if let Some(v) = regra.sugerir {
                    padroes.sugerir = v;
                }
                padroes.atalhos.extend(regra.atalhos.clone());
                if let Some(v) = &regra.principal {
                    padroes.principal.clone_from(v);
                }
                if let Some(v) = &regra.alternativo {
                    padroes.alternativo.clone_from(v);
                }
                if let Some(v) = regra.permissao {
                    padroes.permissao = v;
                }
                if let Some(v) = &regra.pasta {
                    padroes.pasta.clone_from(v);
                }
            }
        }
        padroes
    }
    pub fn atalhos(&self, base: &MapaAtalhos, escopo: &Escopo) -> Result<MapaAtalhos, ErroAtalho> {
        let mut mapa = base.clone();
        let entradas = self.resolver(escopo).atalhos;
        if !entradas.is_empty() {
            mapa.aplicar_lote(&entradas.into_iter().collect::<Vec<_>>())?;
        }
        Ok(mapa)
    }

    // Validar também interseções sem regra própria, antes de publicar qualquer mudança.
    fn validar_atalhos(&self, base: &MapaAtalhos) -> Result<(), String> {
        let mut projetos = std::collections::BTreeSet::from([None]);
        let mut ambientes = std::collections::BTreeSet::from([None]);
        for r in self.regras.iter().filter(|r| !r.atalhos.is_empty()) {
            projetos.insert(r.escopo.projeto.clone());
            ambientes.insert(r.escopo.ambiente.clone());
        }
        for projeto in projetos {
            for ambiente in &ambientes {
                let e = Escopo {
                    projeto: projeto.clone(),
                    ambiente: ambiente.clone(),
                };
                self.atalhos(base, &e).map_err(|erro| {
                    format!(
                        "{} · {} · {erro}",
                        projeto.as_deref().unwrap_or("Todos os projetos"),
                        ambiente.as_deref().unwrap_or("Todos os ambientes")
                    )
                })?;
            }
        }
        Ok(())
    }

    pub fn salvar_atalhos(
        &mut self,
        base: &mut MapaAtalhos,
        arquivo: Option<&Path>,
        escopo: &Escopo,
        novo: Option<MapaAtalhos>,
    ) -> Result<(), String> {
        if escopo == &Escopo::default() {
            let candidato = novo.unwrap_or_default();
            self.validar_atalhos(&candidato)?;
            if let Some(p) = arquivo {
                candidato
                    .salvar_arquivo(p)
                    .map_err(|e| format!("Falha ao salvar atalhos em {}. {e}", p.display()))?;
            }
            *base = candidato;
            return Ok(());
        }
        let mut ajustes = self.ajustes(escopo);
        ajustes.atalhos.clear();
        let mut candidato = Self {
            regras: self.regras.clone(),
            ..Self::default()
        };
        candidato.salvar(ajustes.clone());
        if let Some(novo) = novo {
            let herdado = candidato.resolver(escopo).atalhos;
            for acao in AcaoAtalho::TODAS {
                let valor = novo.combinacao(acao).to_string();
                if valor
                    != herdado
                        .get(&acao)
                        .cloned()
                        .unwrap_or_else(|| base.combinacao(acao).to_string())
                {
                    ajustes.atalhos.insert(acao, valor);
                }
            }
            candidato.salvar(ajustes.clone());
        }
        candidato.validar_atalhos(base)?;
        self.salvar(ajustes);
        self.erro.clone().map_or(Ok(()), Err)
    }

    pub fn salvar(&mut self, ajustes: Ajustes) {
        let mut regras = self.regras.clone();
        regras.retain(|r| r.escopo != ajustes.escopo);
        if ajustes.gerador.is_some()
            || ajustes.sugerir.is_some()
            || ajustes.principal.is_some()
            || ajustes.alternativo.is_some()
            || ajustes.permissao.is_some()
            || ajustes.pasta.is_some()
            || !ajustes.atalhos.is_empty()
        {
            regras.push(ajustes);
        }
        let gravar = || -> io::Result<()> {
            let Some(p) = &self.arquivo else {
                return Ok(());
            };
            let dir = p
                .parent()
                .ok_or_else(|| io::Error::other("Diretório inválido"))?;
            std::fs::create_dir_all(dir)?;
            let tmp = tempfile::NamedTempFile::new_in(dir)?;
            serde_json::to_writer_pretty(tmp.as_file(), &regras)?;
            tmp.persist(p)?;
            Ok(())
        };
        self.erro = gravar()
            .err()
            .map(|e| format!("Alterações apenas nesta sessão. Falha ao salvar preferências. {e}"));
        self.regras = regras;
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::estado::EstadoApp;
    use agi_protocolo::{CorpoEvento, Destino, Evento, Sequencia, ThreadId};

    #[test]
    fn atalhos_por_escopo_herdam_validam_e_restauram() {
        use AcaoAtalho::{FocarBusca, NovaThread};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("atalhos.json");
        let abrir = || Preferencias::carregar(Some(&path), "pc".into());
        let mut prefs = abrir();
        let mut base = MapaAtalhos::default();
        let pc = Escopo {
            projeto: None,
            ambiente: Some("pc".into()),
        };
        let projeto = Escopo {
            projeto: Some("agi".into()),
            ambiente: None,
        };
        let ambos = Escopo {
            projeto: projeto.projeto.clone(),
            ambiente: pc.ambiente.clone(),
        };
        let mudar = |mut mapa: MapaAtalhos, acao, tecla: &str| {
            mapa.aplicar_lote(&[(acao, tecla.to_owned())]).unwrap();
            Some(mapa)
        };
        let ambiente = mudar(base.clone(), NovaThread, "Ctrl+Y");
        prefs
            .salvar_atalhos(&mut base, None, &pc, ambiente)
            .unwrap();
        let conflito = mudar(base.clone(), FocarBusca, "Ctrl+Y");
        assert!(
            prefs
                .salvar_atalhos(&mut base, None, &projeto, conflito)
                .is_err()
        );
        let local = mudar(base.clone(), NovaThread, "Ctrl+I");
        prefs
            .salvar_atalhos(&mut base, None, &projeto, local)
            .unwrap();
        let conjunto = mudar(prefs.atalhos(&base, &ambos).unwrap(), NovaThread, "Ctrl+Q");
        prefs
            .salvar_atalhos(&mut base, None, &ambos, conjunto)
            .unwrap();
        let tecla = |prefs: &Preferencias, base: &MapaAtalhos, e: &Escopo| {
            prefs
                .atalhos(base, e)
                .unwrap()
                .combinacao(NovaThread)
                .to_string()
        };
        let mut prefs = abrir();
        assert_eq!(tecla(&prefs, &base, &ambos), "Ctrl+Q");
        assert_eq!(tecla(&prefs, &base, &pc), "Ctrl+Y");
        assert_eq!(tecla(&prefs, &base, &Escopo::default()), "Ctrl+N");
        prefs.salvar_atalhos(&mut base, None, &ambos, None).unwrap();
        assert_eq!(tecla(&abrir(), &base, &ambos), "Ctrl+I");
        prefs
            .salvar_atalhos(&mut base, None, &projeto, None)
            .unwrap();
        assert_eq!(tecla(&abrir(), &base, &ambos), "Ctrl+Y");
    }

    #[test]
    fn heranca_por_campo_e_restauracao_sobrevivem_ao_reinicio() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("atalhos.json");
        let abrir = || Preferencias::carregar(Some(&path), "pc".into());
        let mut prefs = abrir();
        let escopo = Escopo {
            projeto: Some("agi".into()),
            ambiente: Some("pc".into()),
        };
        prefs.salvar(Ajustes {
            escopo: Escopo {
                ambiente: Some("pc".into()),
                projeto: None,
            },
            permissao: Some(Permissao::Leitura),
            ..Default::default()
        });
        prefs.salvar(Ajustes {
            escopo: escopo.clone(),
            principal: Some(Padroes::default().alternativo),
            ..Default::default()
        });
        let mut prefs = abrir();
        assert_eq!(prefs.resolver(&escopo).principal.modelo, "gpt-6-luna");
        assert_eq!(prefs.resolver(&escopo).permissao, Permissao::Leitura);
        assert_eq!(prefs.resolver(&Escopo::default()).principal.modelo, "haiku");
        prefs.salvar(Ajustes {
            escopo: escopo.clone(),
            ..Default::default()
        });
        assert_eq!(abrir().resolver(&escopo).principal.modelo, "haiku");
    }

    #[test]
    fn limite_muda_apenas_a_proxima_thread_em_ambas_as_direcoes() {
        for inverter in [true, false] {
            let mut app = EstadoApp::new();
            app.preferencias = Preferencias::carregar(None, "pc".into());
            let mut p = Padroes::default();
            if inverter {
                std::mem::swap(&mut p.principal, &mut p.alternativo);
            }
            app.preferencias.salvar(Ajustes {
                principal: Some(p.principal.clone()),
                alternativo: Some(p.alternativo.clone()),
                ..Default::default()
            });
            let id = ThreadId("origem".into());
            for (seq, corpo) in [
                (
                    1,
                    CorpoEvento::TurnoNoProjeto {
                        destino: Destino {
                            agente: Some(p.principal.agente),
                            ..Default::default()
                        },
                        pedido: "oi".into(),
                        modelo: Some(p.principal.modelo.clone()),
                        esforco: Some(Esforco::High),
                        inicio_unix_s: None,
                    },
                ),
                (
                    2,
                    CorpoEvento::TurnoFalhou {
                        motivo: "Sem cota".into(),
                        limite_ate: Some(crate::estado::agora_unix_s() + 3600),
                    },
                ),
            ] {
                app.aplicar_evento(Evento {
                    thread: id.clone(),
                    seq: Sequencia(seq),
                    corpo,
                });
            }
            assert_eq!(app.modelo, p.principal.modelo);
            let nova = app.criar_thread_local(None);
            assert_eq!(app.modelo, p.alternativo.modelo);
            assert_eq!(app.threads[&nova].agente, Some(p.alternativo.agente));
            app.selecionar_thread(&id);
            assert_eq!(app.modelo, p.principal.modelo);
            assert_eq!(app.esforco, Some(Esforco::High));
        }
    }
}
