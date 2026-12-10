# O SQLite do app é a fonte da verdade do histórico

Cada evento de **Turno** é gravado no SQLite do daemon. O id de sessão de cada CLI (`--resume`) é guardado só para continuar a conversa nele. Isso permite trocar o **Agente** de uma **Thread** (o novo recebe um resumo gerado pelo anterior) e mostrar o histórico sem depender do formato de arquivo de cada CLI.

Se o **Agente** anterior não conseguir gerar o resumo (sem login, sem cota), o novo **Agente** começa com um trecho recente do histórico do SQLite.

Uma gravação que o SQLite devolve com erro tem resultado indeterminado: o `fsync` pode falhar depois de o evento ir para o WAL, e ele reaparece após uma queda. O diário não publica o evento e não aceita outra gravação até ser reaberto; ao reabrir, vale o que está no banco. Até lá, replay e assinaturas só entregam até a última sequência confirmada em memória, mesmo que o evento esteja no banco. O produtor só reenvia depois de reabrir e consultar a última sequência: se ela alcança a do erro, o evento entrou. Uma duplicata por reenvio sem essa consulta (por exemplo, depois de uma queda) fica fora da garantia. Considerado: id de evento gerado pelo produtor, com o diário ignorando duplicatas. Escolhido travar até reabrir, que não muda o protocolo: como nada entra depois, a sequência devolvida no erro identifica o evento repetido.
