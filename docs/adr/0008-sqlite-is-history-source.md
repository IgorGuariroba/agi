# O SQLite do app é a fonte da verdade do histórico

Cada evento de **Turno** é gravado no SQLite do daemon. O id de sessão de cada CLI (`--resume`) é guardado só para continuar a conversa nele. Isso permite trocar o **Agente** de uma **Thread** (o novo recebe um resumo gerado pelo anterior) e mostrar o histórico sem depender do formato de arquivo de cada CLI.

Se o **Agente** anterior não conseguir gerar o resumo (sem login, sem cota), o novo **Agente** começa com um trecho recente do histórico do SQLite.

Uma gravação que o SQLite devolve com erro tem resultado indeterminado: o `fsync` pode falhar depois de o evento ir para o WAL, e ele reaparece após uma queda. O diário não publica o evento e não aceita outra gravação até ser reaberto; ao reabrir, vale o que está no banco. Até lá, replay e assinaturas só entregam até a última sequência confirmada em memória, mesmo que o evento esteja no banco. O produtor só reenvia depois de reabrir e consultar a última sequência: se ela alcança a do erro, o evento entrou. Uma duplicata por reenvio sem essa consulta (por exemplo, depois de uma queda) fica fora da garantia. Considerado: id de evento gerado pelo produtor, com o diário ignorando duplicatas. Escolhido travar até reabrir, que não muda o protocolo: como nada entra depois, a sequência devolvida no erro identifica o evento repetido.

O diário JSON Lines das versões anteriores (`diario.jsonl`) é importado uma vez, e a conclusão fica registrada no banco. Para nada ser gravado nele depois da importação, o daemon segura um flock exclusivo no `diario.jsonl` durante toda a vida, criando o arquivo se faltar; preso por outro processo, a abertura falha e nada é importado nem marcado. A guarda de instância do socket não basta: com outro `XDG_RUNTIME_DIR` e o mesmo `XDG_STATE_HOME`, um daemon antigo usaria outro socket. O daemon antigo toma esse mesmo flock, sem esperar, antes de ler ou gravar o arquivo e encerra com erro se não consegue. A garantia vale só enquanto o daemon novo está ativo. Se ele for encerrado, um daemon antigo pode gravar no `diario.jsonl` depois; como o marcador de importação já existe, o novo daemon ignora esses eventos ao voltar. A garantia depende disso: um processo que grave no arquivo sem tomar o flock (versões anteriores a 0f35a28, edição manual) ou um sistema de arquivos sem flock fica fora dela.

Bancos SQLite criados antes de 264e681 (por exemplo, pelo esquema de 955597b, sem a tabela `importacoes`) também têm `user_version` 1, mas são produtos do desenvolvimento do M1.2 e ficam fora da garantia de compatibilidade: o daemon encerra com `no such table: importacoes`, e o banco deve ser recriado. Não há migração para eles.

## Ordem de travas

Sempre nesta ordem, da mais externa para a mais interna; nunca se pede uma trava anterior estando com uma posterior:

1. Guarda de instância do socket (`ouvinte::travar`, em `inicio::iniciar`).
2. `<banco>.abertura` (`diario::travar_abertura`): serializa criação e abertura do banco.
3. `diario.jsonl` (`diario::travar_legado`), sem esperar: preso por outro processo dá `EmUso`.
4. Lock exclusivo do SQLite, com `busy_timeout=0`: preso dá `EmUso`.

Só o passo 2 espera; os demais falham na hora. Por isso não há ciclo de espera entre processos. Um processo antigo (anterior ao SQLite) toma só os passos 1 e 3, nunca o 2.
