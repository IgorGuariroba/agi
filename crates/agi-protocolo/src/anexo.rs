//! Conteúdo portátil dos anexos. Não transmite caminhos nem exige acesso ao disco do cliente.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub const MAX_ANEXOS: usize = 16;
pub const MAX_ARQUIVO: usize = 4 * 1024 * 1024;
pub const MAX_TOTAL: usize = 8 * 1024 * 1024;
const MAX_TEXTO: usize = 256 * 1024;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Anexo {
    pub nome: String,
    pub mime: String,
    /// Texto UTF-8 ou base64 sem prefixo para mídia binária.
    pub dados: Arc<str>,
}

impl std::fmt::Debug for Anexo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Anexo")
            .field("nome", &self.nome)
            .field("mime", &self.mime)
            .field("tamanho", &self.dados.len())
            .finish()
    }
}

fn formato(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        _ if bytes.starts_with(b"\x89PNG\r\n\x1a\n") => Some("image/png"),
        _ if bytes.starts_with(b"\xff\xd8\xff") => Some("image/jpeg"),
        _ if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") => Some("image/webp"),
        _ if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") => Some("audio/wav"),
        _ if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") => Some("image/gif"),
        _ if bytes.starts_with(b"%PDF-") => Some("application/pdf"),
        _ if bytes.starts_with(b"ID3") || matches!(bytes, [255, 251 | 243 | 227, ..]) => {
            Some("audio/mpeg")
        }
        _ if !bytes.contains(&0) && std::str::from_utf8(bytes).is_ok() => Some("text/plain"),
        _ => None,
    }
}

impl Anexo {
    /// Identifica o formato e prepara os dados do anexo para envio.
    ///
    /// # Errors
    ///
    /// Falha se o nome, o tamanho ou o formato do arquivo for inválido.
    pub fn novo(nome: String, bytes: &[u8]) -> Result<Self, String> {
        let mime =
            formato(bytes).ok_or_else(|| format!("{nome}: formato de arquivo não suportado."))?;
        validar(&nome, mime, bytes.len())?;
        let dados = if mime == "text/plain" {
            Arc::from(std::str::from_utf8(bytes).map_err(|e| e.to_string())?)
        } else {
            Arc::from(STANDARD.encode(bytes))
        };
        Ok(Self {
            nome,
            mime: mime.into(),
            dados,
        })
    }
}

fn validar(nome: &str, mime: &str, tamanho: usize) -> Result<(), String> {
    if nome.is_empty() || nome.len() > 255 || nome.contains('/') || nome.contains(char::is_control)
    {
        return Err("Nome de anexo inválido.".into());
    }
    if tamanho == 0 {
        return Err(format!("{nome}: arquivo vazio."));
    }
    if tamanho > MAX_ARQUIVO {
        return Err(format!("{nome}: máximo de 4 MiB por arquivo."));
    }
    if mime == "text/plain" && tamanho > MAX_TEXTO {
        return Err(format!("{nome}: máximo de 256 KiB por texto."));
    }
    Ok(())
}

/// Confere também os dados vindos do socket ou de uma fila restaurada.
///
/// # Errors
///
/// Falha se os anexos excederem os limites ou se houver nome, codificação ou tipo de
/// conteúdo inválido.
pub fn validar_anexos(anexos: &[Anexo]) -> Result<(), String> {
    if anexos.len() > MAX_ANEXOS {
        return Err("Máximo de 16 anexos.".into());
    }
    let mut total = 0;
    for a in anexos {
        if a.dados.len() > MAX_ARQUIVO.div_ceil(3) * 4 {
            return Err("Anexo grande demais.".into());
        }
        let binario;
        let bytes = if a.mime == "text/plain" {
            a.dados.as_bytes()
        } else {
            binario = STANDARD
                .decode(a.dados.as_bytes())
                .map_err(|_| "Base64 inválido.")?;
            &binario
        };
        validar(&a.nome, &a.mime, bytes.len())?;
        if formato(bytes) != Some(a.mime.as_str()) {
            return Err(format!("Tipo inválido para {}.", a.nome));
        }
        total += bytes.len();
        if total > MAX_TOTAL {
            return Err("Os anexos excedem 8 MiB por pedido.".into());
        }
    }
    Ok(())
}

/// Texto para o histórico, sem o conteúdo dos arquivos.
#[must_use]
pub fn resumo(texto: &str, anexos: &[Anexo]) -> String {
    let mut saida = texto.to_owned();
    for a in anexos {
        if !saida.is_empty() {
            saida.push('\n');
        }
        saida.push_str("[Anexo: ");
        saida.push_str(&a.nome);
        saida.push(']');
    }
    saida
}

/// Restrições dos formatos de entrada dos CLIs. O modelo pode impor outros limites.
///
/// # Errors
///
/// Falha se o pedido enviar PDF ao Codex ou áudio ao Claude.
pub fn validar_agente(agente: Option<crate::Agente>, anexos: &[Anexo]) -> Result<(), String> {
    for a in anexos {
        if agente == Some(crate::Agente::Codex) && a.mime == "application/pdf" {
            return Err(format!(
                "{}: selecione Claude para enviar PDF ou converta as páginas em imagens.",
                a.nome
            ));
        }
        if agente == Some(crate::Agente::Claude) && a.mime.starts_with("audio/") {
            return Err(format!(
                "{}: selecione Codex para enviar áudio ou use o ditado.",
                a.nome
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn rejeita_tipo_adulterado_e_dados_invalidos() {
        let mut anexo = Anexo::novo("foto.png".into(), b"\x89PNG\r\n\x1a\n").expect("png");
        anexo.mime = "image/jpeg".into();
        assert!(validar_anexos(std::slice::from_ref(&anexo)).is_err());
        anexo.dados = "!!!".into();
        assert!(validar_anexos(&[anexo]).is_err());
        assert!(Anexo::novo("arquivo".into(), b"\0\xff").is_err());
        assert!(Anexo::novo("texto".into(), &vec![b'x'; MAX_TEXTO + 1]).is_err());
    }

    #[test]
    fn respeita_formatos_do_agente() {
        let pdf = Anexo::novo("doc.pdf".into(), b"%PDF-1.7").expect("pdf");
        let audio = Anexo::novo("voz.wav".into(), b"RIFF1234WAVE").expect("wav");
        assert!(validar_agente(Some(crate::Agente::Claude), std::slice::from_ref(&audio)).is_err());
        assert!(validar_agente(Some(crate::Agente::Codex), std::slice::from_ref(&pdf)).is_err());
        assert!(validar_agente(Some(crate::Agente::Claude), &[pdf]).is_ok());
        assert!(validar_agente(Some(crate::Agente::Codex), &[audio]).is_ok());
    }
}
