# App standalone em Rust, sem reaproveitar o servidor Node do T3 Code

O app é Rust com backend local próprio (ver ADR 0005), que gerencia **Projetos**, **Threads** e **Sessões**. Não é cliente do servidor T3 Code. Isso evita Node e WebKit na pilha, ao custo de reimplementar a parte de backend que o T3 Code já tem.
