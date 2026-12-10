# Caixa de entrada própria como ponto único, não o Discord

Todas as **Mensagens externas** chegam à **Caixa de entrada** do próprio app, e o roteamento para as **Threads** vive ali. Discord é só mais um **Canal**. Considerado e descartado: usar um servidor Discord como hub, porque ele resolveria threads de graça, mas deixaria o roteamento e o histórico dependentes de um serviço de terceiros. Consequência: o app precisa de uma conexão de saída com cada **Canal** (polling ou websocket), não de um endpoint público.
