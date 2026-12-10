# Canais dirigidos por CLIs externas, como os Agentes

Cada **Canal** é um processo CLI externo (ex.: uma CLI de WhatsApp em Go sobre a biblioteca whatsmeow, protocolo do WhatsApp Web) que o daemon lança e com o qual troca eventos JSON, do mesmo jeito que faz com os **Agentes** (ADR 0006). Assim adicionar um **Canal** é instalar uma CLI e escrever um adaptador fino, sem SDK de cada serviço dentro do app. Considerado: WhatsApp Business Cloud API, oficial mas exige número de negócio e verificação na Meta. Risco aceito: protocolo não oficial pode banir o número; usar número secundário.
