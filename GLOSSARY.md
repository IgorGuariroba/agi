# agi

Cliente desktop mínimo, em Rust e com renderização por GPU, para conversar com agentes de código (Claude Code, Codex, Google/Gemini) sobre projetos locais.

## Linguagem

**Agente**:
Programa externo de IA para código (Claude Code, Codex, Gemini CLI) que faz o trabalho de fato. O app dirige o Agente; não implementa o próprio loop.
_Evitar_: bot, assistente

**Provedor**:
A integração que fala com um **Agente** específico. Existe um **Provedor** por **Agente**.
_Evitar_: integração, API, fabricante

**Fabricante**:
Empresa que treina o **Modelo** (Anthropic, OpenAI, Google).
_Evitar_: provedor

**Modelo**:
LLM escolhido dentro de um **Agente** (ex.: Claude Opus 5.5, GPT-6.2-Sol). Cada **Agente** oferece seu próprio catálogo de **Modelos**.
_Evitar_: agente, provedor

**Esforço**:
Nível de raciocínio aplicado a um **Modelo** em um **Turno**. Os níveis disponíveis dependem do **Agente** e do **Modelo**; alguns não têm **Esforço**.
_Evitar_: reasoning, thinking

**Configuração inicial**:
Tela mostrada no primeiro uso do app, para preparar os **Agentes** antes de abrir um **Projeto**. Sai por "Iniciar sem Agente" e não volta depois.
_Evitar_: onboarding, boas-vindas

**Configurar manual**:
Caminho do **Provedor** Codex que grava a instância com a configuração informada à mão (`setupMode: existing`), em vez de entrar pela conta.

**Projeto**:
Pasta local, normalmente um repositório, onde um **Agente** trabalha.
_Evitar_: workspace, repositório

**Thread**:
Conversa persistente com um **Agente** dentro de um **Projeto**. Guarda seus **Turnos** e pode trocar de **Agente** ao longo do tempo.
_Evitar_: chat, sessão

**Thread isolada**:
**Thread** que trabalha numa cópia própria do **Projeto** (git worktree), para não colidir com outras **Threads** em **Chat paralelo**.
_Evitar_: sandbox, branch

**Permissão**:
O que o **Agente** pode fazer sem aprovação numa **Thread** (ler, editar, executar). **Turnos** externos herdam a **Permissão** da **Thread**.
_Evitar_: modo, acesso

**Sessão**:
Execução contínua de um **Agente** que atende uma **Thread**.
_Evitar_: thread, conversa

**Turno**:
Um pedido dentro de uma **Thread** (seu, de uma **Tarefa agendada** ou de uma **Mensagem externa**) e a resposta do **Agente** a ele.
_Evitar_: mensagem, rodada

**Diff do Turno**:
Mudanças que o próprio **Agente** reportou ter feito durante um **Turno**. Numa **Thread isolada**, coincide com as **Mudanças no Projeto**.
_Evitar_: patch, changeset, diff

**Mudanças no Projeto**:
Tudo que mudou na pasta do **Projeto**, de qualquer autor (outras **Threads**, seu editor).
_Evitar_: diff, alterações

**Fila**:
Pedidos que aguardam a vez numa **Thread**. Cada **Thread** tem no máximo um **Turno** ativo; os demais esperam na **Fila**, visíveis e editáveis.
_Evitar_: backlog, pendentes

**Aprovação pendente**:
Ação de ferramenta que o **Agente** quer executar e que espera você aprovar ou recusar. Espera sem prazo.
_Evitar_: permissão, prompt

**Chat paralelo**:
Mais de uma **Thread** com **Sessão** ativa ao mesmo tempo, cada uma com seu **Agente**.
_Evitar_: aba, split

**Subagente**:
Um **Agente** iniciado por outro **Agente** para uma tarefa delegada dentro de uma **Thread**.
_Evitar_: worker, sub-thread

**Ambiente**:
Máquina onde o app roda e onde os **Projetos** e **Agentes** existem.
_Evitar_: máquina, host, servidor

**Dispositivo**:
Cliente que controla um **Ambiente** remotamente, como celular ou outro computador.
_Evitar_: cliente, controle

**Tarefa agendada**:
Um pedido que roda sozinho num horário definido, dentro de um **Projeto** e de um **Ambiente**, e gera um **Turno** em uma **Thread**.
_Evitar_: cron, job, rotina

## Canais

**Canal**:
Integração com um serviço de mensagem externo (WhatsApp, Telegram, Instagram, Discord). Um **Canal** não é uma sala: é o serviço inteiro.
_Evitar_: sala, grupo, channel (quando for sala do Discord, use **Sala externa**)

**Caixa de entrada**:
Ponto único do app onde chegam e saem as **Mensagens externas** de todos os **Canais**. É a fonte da verdade do roteamento; o Discord é só mais um **Canal**.
_Evitar_: canal único, hub

**Conversa externa**:
Chat, DM ou grupo dentro de um **Canal** (ex.: um número de WhatsApp, um chat do Telegram).
_Evitar_: sala, contato

**Endereço**:
Par **Canal** + **Conversa externa** que diz para onde uma mensagem vai.
_Evitar_: destino, alvo

**Vínculo**:
Ligação entre uma **Thread** e uma **Conversa externa**. Uma **Thread** tem N **Vínculos**; uma **Conversa externa** aponta para uma **Thread**.
_Evitar_: link, mapeamento

**Remetente**:
Quem enviou uma **Mensagem externa**, identificado por **Canal** + id. Cada **Vínculo** tem sua lista de **Remetentes** autorizados; num grupo, a autorização é por pessoa.
_Evitar_: usuário, contato

**Mensagem externa**:
Mensagem que entra ou sai por um **Canal**, com **Remetente**, **Endereço** e a flag **Resposta esperada**.
_Evitar_: notificação, webhook

**Resposta esperada**:
Flag numa **Mensagem externa** de saída indicando que a **Thread** aguarda retorno daquela **Conversa externa**.
_Evitar_: ack, confirmação

## Paridade

**Régua**:
Versão congelada do T3 Code que define o comportamento e a aparência esperados no AGI.

**Item de paridade**:
Menor característica da **Régua** que um juiz consegue verificar de forma independente.

**Inventário**:
Conjunto dos **Itens de paridade** organizados por área.

**Fronteira**:
Estados da **Régua** já encontrados cuja exploração ainda está incompleta.

**Fatia**:
Grupo de **Itens de paridade** entregue em conjunto.

**Veredito**:
Resultado da avaliação independente de um **Item de paridade** pelo juiz. Pode ser aprovação, reprovação ou bloqueio válido.

**Auditoria cega**:
Exploração independente da **Régua** em que o juiz só consulta o **Inventário** depois de registrar suas descobertas.

## Termos mantidos em inglês

Nomes que o AGI mostra iguais à **Régua**. O `comparar` de `scripts/paridade.py` aceita estes e avisa de qualquer outro texto em inglês idêntico ao da **Régua**.

- Claude, Claude Code, Codex, Antigravity, Gemini CLI, Grok Build, Kiro, Muse Code, OpenCode, Pi, fx, Nova, Stakpak: nomes de **Agentes**
- ChatGPT, OpenAI, Anthropic, Anthropic Console, Google: produtos e **Fabricantes**
- T3 Code: nome da **Régua**
