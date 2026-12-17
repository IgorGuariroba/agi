# Ler em voz alta: como a régua faz

Observado pela interface da régua (`v0.1.17-nightly.20261214.6235`, Settings > Voice > Read aloud) em 2026-12-17. Capturas nesta pasta.

## Botão na resposta

- Com o provedor em **Off** (padrão), a resposta mostra só copiar, ramificar, responder e a hora: **não há botão de ouvir** (`capturas-t3code/M03-conversa/F07-acoes-de-mensagem/01-reply-to-response.png`).
- Descrição do campo: "Read completed replies with the play button beside Copy. Hosted providers receive the response text through the selected environment; a local model runs on it."

## Menu "Speech provider" (`01-provedor-menu.png`)

| Grupo | Opção | Ícone |
| --- | --- | --- |
| — | Off | alto-falante cortado |
| On this device | System voices | alto-falante |
| On an environment | `<nome do ambiente>` (ex.: omarchy-desk) | monitor |
| Cloud via `<ambiente>` | Grok TTS, OpenRouter, ElevenLabs | marca de cada um |

## System voices (`02-system-voices.png`)

Campos: **Voice** (texto; "An empty value uses the provider's default voice."), **Speed** (1×), **Skip code blocks** (interruptor, ligado), **Preview** ("Play a short sample using the selected speech provider.", botão "Play preview").

## Modelo local no ambiente (`03-ambiente-local.png`)

- **Models**: "Downloaded once to the selected environment, which reads replies without the text leaving it." Busca, filtro de idioma (English) e ordenação (Recommended); lista com nome, selo "Recommended", descrição, nº de idiomas, tamanho e botão **Download**. Ao fim, "Use existing".
- Catálogo (30 modelos), por exemplo: Kokoro (6 idiomas, 245 MB), Piper ("One English voice. Tiny, and fast on any computer.", 124 MB), Pocket TTS, Supertonic 3, Qwen3-TTS.
- Depois: **Voice**, **Speed**, **Word timing** ("Download 242 MB"), **Skip code blocks**, **Preview**.

## Nuvem

Escolher OpenRouter abre o diálogo "Read replies aloud with OpenRouter?": "Replies you play are sent to OpenRouter through omarchy-desk, which bills its API key. The key is shared with dictation." Botões "Sign in with OpenRouter", campo "or paste an API key", "Cancel" e "Save and enable" (desabilitado com o campo vazio).
