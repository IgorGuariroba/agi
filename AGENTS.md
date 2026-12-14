# Guia de desenvolvimento do AGI

Consulte o [glossário](GLOSSARY.md), as [decisões de arquitetura](docs/adr/) da área alterada e as [instruções de contribuição](CONTRIBUTING.md). Preserve as alterações locais que já existiam.

## Código Rust

- Propague falhas recuperáveis com `Result` e `?` ou trate-as com contexto. Evite `unwrap()`, `expect()`, `panic!` e indexação sem garantia de limites em produção. Use correspondência exaustiva nos enums.
- Represente IDs distintos com tipos próprios e estados mutuamente exclusivos com enums. Valide entradas externas na fronteira e preserve a compatibilidade do protocolo.
- Prefira referências e transferência de propriedade. Em caminhos frequentes, explique por que uma cópia de dados é necessária. Use `Arc::clone` para compartilhar um recurso. Na UI, leia o histórico por referência e aplique ações após desenhar.
- Use um dono claro para cada recurso. Evite ciclos fortes em callbacks e referências de volta. Use `Weak` quando o observador não deve prolongar a vida do dono. Garanta o encerramento de tarefas, processos e sockets.
- O workspace proíbe `unsafe`. Corrija a causa dos avisos. Não desative lints, remova asserções ou reduza os limites do CI para obter um resultado verde.

## Concorrência e persistência

- Use APIs assíncronas para temporizadores, processos e arquivos no Tokio. Isole SQLite, bibliotecas síncronas e CPU intensiva com `spawn_blocking` ou um conjunto limitado de threads. Confira também funções auxiliares chamadas pelo código assíncrono.
- Mantenha seções críticas curtas. Solte guardas síncronas antes de `.await` e antes de chamar callbacks. Documente a ordem das travas e o que acontece se o chamador cancelar.
- Respeite a [ordem de travas do diário](docs/adr/0008-sqlite-is-history-source.md). Publique somente eventos persistidos e preserve a ordem entre replay e assinatura. Mantenha os erros de concorrência visíveis.
- Prefira barreiras, canais e sinais explícitos de conclusão nos testes. Use timeout para limitar a espera. Uma falha intermitente exige investigação mesmo quando uma repetição passa.

## Antes de concluir

1. Para bugs, reproduza o problema e adicione um teste de regressão que falhe antes da correção. Para mudanças de desempenho, compare os mesmos cenários com a base.
2. Rode `cargo fmt --all --check`, `cargo fmt --manifest-path fuzz/Cargo.toml --check`, `cargo clippy --locked --workspace --all-targets --all-features -- -D warnings` e `cargo test --locked --workspace`.
3. Para concorrência, rode `bash scripts/testar_concorrencia.sh`. Para o protocolo, rode `bash scripts/testar_fuzz.sh`. Para a UI ou o diário, rode `python3 scripts/verificar_desempenho.py HEAD`. O teste de alocações roda na suíte normal.
4. Antes do push, confira `git diff --check` e use `bash scripts/verificar_ci.sh`. Informe falhas e verificações que não puderam ser executadas.

## Paridade com o T3 Code

Para continuar a missão de paridade, siga [docs/paridade/retomar.md](docs/paridade/retomar.md). O estado e as decisões do usuário estão em [docs/paridade/estado.md](docs/paridade/estado.md).
