# Contribuindo

Atualize a base com `git switch master` e `git pull --ff-only`. Crie uma branch com `git switch -c tipo/descricao`, faça os commits e envie com `git push -u origin HEAD`. Abra um PR para master e acompanhe os checks e reviews até o merge. Faça o merge somente com todos os checks verdes.

Ative os hooks em cada clone com `git config core.hooksPath .githooks`. Use o Rust definido em `rust-toolchain.toml` e o Gitleaks 8.30.1 (com mise, instale com `mise install gitleaks@8.30.1`). O commit verifica os arquivos staged e a formatação. O push verifica o destino, roda Clippy e os testes.

Em emergência, prefixe apenas o comando necessário com `AGI_HOOKS_EMERGENCIA=1`. O hook imprime um aviso e pula as verificações locais daquele comando. Registre o motivo no PR.

Para validar a paridade no CI local, prepare o ambiente Python uma vez por checkout com os comandos da [bancada de paridade](docs/paridade/regua.md#preparação-em-cada-checkout). O verificador e os testes padrão usam apenas as dependências de `scripts/requirements-paridade.txt`. As capturas de integração exigem a instalação congelada, o Chrome headless e Vulkan.

## Qualidade de código

Para aplicar a formatação, rode `cargo fmt --all` e `cargo fmt --manifest-path fuzz/Cargo.toml`. O pacote `fuzz` fica fora do workspace. Acrescente `--check` a cada comando para verificar sem alterar arquivos.

Lints do workspace (`[workspace.lints]` no `Cargo.toml`): `clippy::pedantic`, `unsafe_code` proibido, `unwrap`/`expect` só em testes. O CI trata todo aviso como erro.

| Verificação | Local (hook) | CI |
| --- | --- | --- |
| Rustfmt (workspace e `fuzz`) | pre-commit | `rust` |
| Clippy + pedantic, `-D warnings` | pre-push | `rust` |
| Testes (`cargo-nextest` + `cargo test --doc`) | pre-push (fallback `cargo test`) | `rust` |
| Dependências não usadas (`cargo shear`) | pre-push | `qualidade` |
| Ortografia em código (`typos`) | pre-push | `qualidade` |
| Formatação de TOML (`taplo`) | pre-commit | `qualidade` |
| Workflows (`actionlint`) | `scripts/verificar_ci.sh` | `qualidade` |
| Documentação sem avisos (`cargo doc -D warnings`) | pre-push | `qualidade` |
| Cobertura mínima de 80% de linhas (`cargo-llvm-cov`, sem `src/main.rs`) | — | `qualidade` |
| Markdown (`markdownlint`) e links locais (`lychee --offline`) | — | `qualidade` |
| Segurança dos workflows (`zizmor`) | — | `seguranca` |
| Testes de mutação em módulos críticos (`cargo-mutants`, `.cargo/mutants.toml`) | — | semanal (`mutants.yml`) |
| Fuzzing no parser do protocolo (`cargo-fuzz`, `fuzz/`) | — | todo PR e semanal (`fuzz.yml`) |
| Concorrência e reabertura do SQLite | `bash scripts/testar_concorrencia.sh` | `rust` |
| Alocações por quadro e liberação de recursos | suíte de testes | `rust` |
| Benchmarks Criterion | `python3 scripts/verificar_desempenho.py HEAD` | `desempenho` em todo PR |
| Links externos (`lychee`) | — | semanal (`links.yml`) |
| Segredos (`gitleaks`) | pre-commit | `seguranca` |
| Vulnerabilidades, licenças, banidos (`cargo deny`) | — | `seguranca` |

### Prevenção de regressões

O [guia para agentes](AGENTS.md) descreve as regras de implementação. O Clippy verifica panics, clones, guardas síncronas atravessando `.await`, futures grandes e usos inadequados de mutexes. Os auxiliares de teste com falha intencional usam `#[expect]` com justificativa local.

O teste `cargo test -p agi-daemon --test bloqueios` analisa chamadas diretas em funções e blocos assíncronos do daemon. Reconhece importações explícitas e distingue closures de `spawn_blocking`. A revisão humana cobre macros, tipos de receptores, chamadas indiretas e trabalho de CPU. A suíte de concorrência roda cinco vezes e para na primeira falha. O teste de memória compara quadros com 100 diffs recolhidos de 1 byte e 64 KiB, com margem de 512 KiB por quadro. Testes de referências fracas verificam o fim da assinatura do diário e do supervisor de conexão.

Para executar os dois alvos de fuzzing, instale `rustup toolchain install nightly-2026-12-11 --profile minimal` e `cargo +nightly-2026-12-11 install --locked cargo-fuzz --version 0.13.2`. Rode `bash scripts/testar_fuzz.sh 30` para usar 30 segundos por alvo, como nos PRs.

### Medições de desempenho

Rode `cargo bench --locked -p agi-ui --bench desempenho` para medir serialização, leitura do protocolo, validação de anexo de 1 MiB, gravação em SQLite, replay de 1.000 eventos, entrega a 16 assinantes e quadros de 100, 1.000 e 10.000 turnos. A UI roda sem GPU e usa transporte em memória.

Use `python3 scripts/verificar_desempenho.py origin/master` com a referência local desejada. O script extrai a base em um diretório temporário, sem alterar o checkout. O CI compara a base do PR e o resultado proposto na mesma máquina. Quando a base ainda não contém o benchmark, o CI exige a execução de todos os cenários e informa a medição inicial. Para comparar pelo script de CI local, defina `AGI_BASE_BENCH` (padrão `HEAD`).

O teste falha quando o limite inferior do intervalo de confiança de 95% da mediana atual supera em mais de 25% o limite superior da base. O critério conservador reduz o efeito de oscilações do executor. Investigue a carga da máquina e o cenário antes de alterar o limite. Para tornar os resultados obrigatórios para merge, configure na proteção da branch os checks `rust`, `qualidade`, `seguranca`, `desempenho` e `fuzz`.

### E2E com Agentes reais

Os testes E2E determinísticos (daemon real, socket Unix, SQLite e CLI simulado) rodam em todo PR. A suíte com o Claude Code real fica ignorada por padrão, pois exige conta e rede, e é obrigatória antes de concluir um marco:

```sh
AGI_E2E_REAL=1 cargo test -p agi-daemon --test claude_real -- --ignored --test-threads=1
```

`AGI_CLAUDE_MODELO` troca o **Modelo** (padrão `haiku`).

## Release

Quando um PR altera `crates/`, `packaging/` ou `assets/` e entra na `master`, o workflow `pr-release.yml` calcula a próxima versão com `scripts/proxima_versao.py` (incrementando o sufixo em pré-releases ou usando Conventional Commits em versões estáveis), atualiza `Cargo.toml`, `Cargo.lock` e `fuzz/Cargo.lock` na branch `release/proxima`, abre ou atualiza o PR `release: v<versão>` e aguarda o CI e o fuzzing do evento `pull_request`. Execuções avulsas por `workflow_dispatch` não satisfazem essa verificação. O bot só faz o merge se ambos passarem no commit gerado e a `master` continuar atualizada. Em seguida, dispara `tag-automatica.yml` explicitamente, pois o merge com `GITHUB_TOKEN` não aciona workflows de push. Também é possível fazer o bump manualmente em um PR próprio (por exemplo, ao trocar de canal `beta` para `estável`). No push para `master`, o workflow `tag-automatica.yml` lê `version` em `[workspace.package]` no `Cargo.toml`, cria a tag `v<versão>` no commit do merge caso ela ainda não exista e dispara `release.yml` nessa tag. Merges sem mudança de versão não criam tag.

Para disparar os testes sem intervenção, configure o secret de Actions
`RELEASE_PR_TOKEN` com um token fine-grained restrito a este repositório e
permissões de leitura e escrita em Contents e Pull requests. Só a etapa de
envio da branch e abertura do PR usa esse token. Sem ele, o GitHub exige que
um mantenedor aprove os workflows no PR criado pelo `GITHUB_TOKEN`. O job
aguarda até o limite de 60 minutos. Se expirar, aprove os testes e faça o
merge pelo GitHub depois de todos passarem.

No `release.yml` (seja via `tag-automatica.yml` ou por tag manual), uma tag `v*` só é aceita se o commit dela já estiver na `master` (o workflow falha antes de compilar se a tag vier de branch paralela ou se o dispatch não apontar para uma tag `v*`). Depois roda o CI completo no mesmo commit; só se ele passar o release é publicado, compilado com `cargo auditable`, com pacote `.tar.gz` (`agi-daemon`, `agi-ui`, `agi`, `agi-daemon.service`, `AGI.desktop`, `agi.svg`), script `install.sh` para instalação sem `sudo`, SBOM CycloneDX (`.cdx.json` por binário), `.sha256` e atestado de origem (verifique com `gh attestation verify <arquivo> -R IgorGuariroba/agi`). Tags com sufixo pré-release (como `v0.2.0-alfa.1`) são publicadas como pré-release para o canal `alfa`. Actions ficam fixadas por SHA e o Dependabot abre PRs semanais agrupados.
