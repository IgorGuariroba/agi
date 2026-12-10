# Contribuindo

Atualize a base com `git switch master` e `git pull --ff-only`. Crie uma branch com `git switch -c tipo/descricao`, faça os commits e envie com `git push -u origin HEAD`. Abra um PR para master e acompanhe os checks e reviews até o merge. Faça o merge somente com todos os checks verdes.

Ative os hooks em cada clone com `git config core.hooksPath .githooks`. Use o Rust definido em `rust-toolchain.toml` e o Gitleaks 8.30.1 (com mise, instale com `mise install gitleaks@8.30.1`). O commit verifica os arquivos staged e a formatação. O push verifica o destino, roda Clippy e os testes.

Em emergência, prefixe apenas o comando necessário com `AGI_HOOKS_EMERGENCIA=1`. O hook imprime um aviso e pula as verificações locais daquele comando. Registre o motivo no PR.
