# 0013 — Instalação sem sudo e atualização segura de UI, daemon e CLI

**Status** — Aceita. Complementa a [ADR 0005](0005-daemon-plus-ui-client.md), a [ADR 0008](0008-sqlite-is-history-source.md) e a [ADR 0010](0010-daemon-ui-protocol.md).

## Contexto

O `agi` separa backend persistente (`agi-daemon`) e cliente desktop (`agi-ui`) falando por socket Unix privado (`$XDG_RUNTIME_DIR/agi/daemon.sock`) e guardando o histórico no SQLite do daemon (`$XDG_STATE_HOME/agi/diario.sqlite3`). A distribuição e atualização no desktop Linux (especialmente Omarchy) precisam funcionar sem privilégios de administrador (`sudo`), integrar ao lançador de aplicativos e evitar que UI e daemon fiquem em versões incompatíveis ou que um **Turno** ou **Aprovação pendente** seja interrompido ou corrompido durante uma atualização.

Também é necessário garantir integridade e auditabilidade dos binários distribuídos sem depender da infraestrutura do usuário ou publicar fora do pipeline oficial.

## Decisão

1. **Instalação por usuário sem `sudo` (M1.9, M1.10)**:
   - O pacote de release (`agi-<tag>-linux-x86_64.tar.gz`) contém `agi-daemon`, `agi-ui`, `agi`, `agi-daemon.service`, `AGI.desktop` e `agi.svg`.
   - O instalador (`packaging/install.sh`) verifica SHA-256 antes de extrair, valida que todas as entradas do tar são seguras e pertencem à lista permitida, instala os binários em `~/.local/bin` (ou `$AGI_BIN_DIR`), a unidade systemd de usuário em `$XDG_CONFIG_HOME/systemd/user/agi-daemon.service`, o atalho em `$XDG_DATA_HOME/applications/AGI.desktop` e o ícone em `$XDG_DATA_HOME/icons/hicolor/scalable/apps/agi.svg`.
   - Quando o barramento `systemd --user` está disponível, a unidade é habilitada e iniciada sem `sudo`.

2. **Atualização conjunta e segura por canal (M2.11)**:
   - Canais suportados: `estavel` (somente releases estáveis, sem `prerelease`) e `alfa` (inclui pré-releases, escolhendo a maior versão SemVer).
   - O pacote `agi-atualizacao` fornece o backend compartilhado, a API assíncrona para `agi-ui` (`ControladorAtualizacaoUi`) e a CLI `agi atualizar`.
   - `agi-ui`, `agi-daemon`, `agi` e os arquivos de empacotamento são baixados, verificados por SHA-256, validados quanto à integridade do arquivo tar e formato dos binários, e substituídos juntos em uma única transação local.
   - Antes de iniciar a troca, o atualizador consulta o socket Unix existente via protocolo v1 (`Assinar { desde: Sequencia(0) }` seguido de EOF ou acompanhamento ao vivo). Se houver **Turno** ativo ou **Aprovação pendente**, a política padrão recusa (`DaemonOcupado`) e a política `QuandoTerminar` prepara o staging validado e aguarda o encerramento natural do **Turno** e das aprovações antes de aplicar.
   - Antes de subir a nova versão que pode migrar o esquema SQLite, e com o daemon parado, é criada uma cópia consistente e verificada do banco (`VACUUM INTO` seguido de `PRAGMA integrity_check`).
   - Após substituir os arquivos e reiniciar o daemon, o atualizador verifica a integridade dos binários instalados, o estado ativo do serviço e a comunicação real UI↔daemon no socket Unix (envelope versionado e preservação da sequência do diário). Se qualquer verificação falhar, executa rollback automático dos binários, dos arquivos de empacotamento e do banco SQLite.

3. **Auditabilidade e SBOM no release (Q.6)**:
   - Os binários de release são compilados com `cargo auditable`, acompanhados de SBOM CycloneDX 1.5 por binário (`cargo-cyclonedx`), arquivo `.sha256` e atestado SLSA (`actions/attest-build-provenance`).

## Falhas e garantias

- **O que acontece quando a operação falha no meio**:
  - Falha no download, na verificação SHA-256, na inspeção do `.tar.gz`, na validação dos binários ou no bloqueio por daemon ocupado não altera nenhum binário, arquivo de empacotamento, serviço ou banco SQLite.
  - Falha após parar o daemon ou durante a substituição, subida ou verificação pós-troca dispara rollback automático imediato: para o daemon novo (se ativo), restaura binários e empacotamento anteriores, restaura o backup do SQLite (removendo `-wal` e `-shm` residuais) e reinicia o daemon anterior, validando a comunicação restaurada. O erro devolve `ErroAtualizacao::Revertida` informando se o rollback foi bem-sucedido.
- **Qual garantia vale depois de uma queda do processo e depois de uma queda de energia**:
  - Escritas de arquivos críticos, configuração, metadados e troca de binários usam arquivo temporário no mesmo diretório de destino, permissões explícitas, `sync_all()` e `rename()` atômico seguido de `fsync` do diretório pai. A substituição de binários em execução via `rename` nunca falha com `ETXTBSY`.
  - O backup SQLite é gerado via `VACUUM INTO` em arquivo exclusivo `0600`, sincronizado em disco e validado com `PRAGMA integrity_check` antes de substituir o daemon.
  - O registro `transacao.json` é gravado antes de parar o daemon e removido apenas após a verificação de comunicação pós-troca. O registro `versao-instalada.json` só é atualizado após a verificação completa passar. Se o processo cair no meio, o backup em `$XDG_STATE_HOME/agi/atualizacao/backup/` permanece intacto em disco para inspeção ou recuperação.
- **Qual é a ordem de locks ou recursos**:
  - Estende a ordem de travas da [ADR 0008](0008-sqlite-is-history-source.md#ordem-de-travas) pelo lado externo, sem inversão:
    0. `$XDG_STATE_HOME/agi/atualizacao/atualizacao.lock` (`flock` exclusivo sem espera): serializa operações de atualização (`AtualizacaoEmAndamento` se já estiver em curso).
    1. Parada limpa do `agi-daemon` via serviço (libera as travas 1 a 4 da ADR 0008).
    2. `$XDG_STATE_HOME/agi/diario.sqlite3.abertura` (mesma trava 2 da ADR 0008): tomada apenas durante `VACUUM INTO` ou restauração de backup com o daemon parado, e liberada antes de iniciar o daemon.
- **Quem reenvia depois de uma falha e como reconhece o que já entrou**:
  - A UI ou o usuário pode reexecutar a verificação ou atualização com segurança: a leitura de `versao-instalada.json` reflete somente a última versão totalmente validada.
  - Uma atualização agendada em `pendente.json` armazena tag, canal e SHA-256 esperado e revalida os hashes dos arquivos preparados antes de aplicar.

## Consequências

- **Mais fácil**: instalar sem `sudo`, atualizar UI + daemon + CLI de forma coordenada por GUI ou CLI, adiar atualização para o fim de **Turnos** sem alterar o daemon nem quebrar o protocolo v1, auditar dependências embarcadas e SBOM em cada release.
- **Mais difícil**: o processo de rollback pressupõe que o atualizador gerenciou os arquivos no layout esperado; o download de releases requer `curl` com TLS 1.2+ no sistema.
- **Fora da garantia**: modificações manuais nos binários ou no banco fora do instalador/atualizador, sistemas de arquivos sem `flock` ou sem atomicidade de `rename`, e downgrades manuais fora de uma transação com backup compatível.
