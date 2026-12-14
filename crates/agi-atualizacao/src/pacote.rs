//! Extração defensiva de pacotes `.tar.gz` e validação de binários ELF Linux.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;

use crate::caminhos::garantir_diretorio;
use crate::erro::ErroAtualizacao;
use crate::sha256::Sha256;

/// Limite máximo de bytes descomprimidos aceito por pacote (256 MiB).
pub const LIMITE_PACOTE_DESCOMPRIMIDO_BYTES: u64 = 256 * 1024 * 1024;

const ARQUIVOS_OBRIGATORIOS: [&str; 6] = [
    "agi-daemon",
    "agi-ui",
    "agi",
    "agi-daemon.service",
    "AGI.desktop",
    "agi.svg",
];

const ARQUIVOS_PERMITIDOS: [&str; 7] = [
    "agi-daemon",
    "agi-ui",
    "agi",
    "agi-daemon.service",
    "AGI.desktop",
    "agi.svg",
    "manifest.json",
];

const BINARIOS_EXECUTAVEIS: [&str; 3] = ["agi-daemon", "agi-ui", "agi"];

/// Conteúdo extraído e validado de um pacote `.tar.gz`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PacoteExtraido {
    /// Diretório de destino contendo todos os arquivos extraídos.
    pub dir: PathBuf,
    /// Mapa de nome de arquivo para SHA-256 hexadecimal calculado durante a extração.
    pub hashes: BTreeMap<String, String>,
}

/// Contrato de validação para executáveis extraídos antes de substituírem os atuais.
pub trait ValidadorBinario: fmt::Debug + Send + Sync {
    /// Verifica se o arquivo em `caminho` é um executável válido para este ambiente.
    ///
    /// # Errors
    ///
    /// Falha se o binário não puder ser lido ou não atender aos requisitos do validador.
    fn validar(&self, caminho: &Path) -> Result<(), ErroAtualizacao>;
}

/// Validador estrito para produção: exige ELF 64-bit little-endian `x86_64` Linux.
#[derive(Debug, Default, Clone, Copy)]
pub struct ValidadorElfLinux;

impl ValidadorBinario for ValidadorElfLinux {
    fn validar(&self, caminho: &Path) -> Result<(), ErroAtualizacao> {
        let mut f = File::open(caminho)?;
        let mut cabecalho = [0u8; 20];
        f.read_exact(&mut cabecalho).map_err(|_| {
            ErroAtualizacao::PacoteInvalido(format!(
                "binário muito pequeno para ser ELF válido: {}",
                caminho.display()
            ))
        })?;

        if cabecalho[0..4] != [0x7f, b'E', b'L', b'F'] {
            return Err(ErroAtualizacao::PacoteInvalido(format!(
                "{} não possui assinatura ELF",
                caminho.display()
            )));
        }
        // EI_CLASS = 2 (64-bit), EI_DATA = 1 (little endian).
        if cabecalho[4] != 2 || cabecalho[5] != 1 {
            return Err(ErroAtualizacao::PacoteInvalido(format!(
                "{} não é ELF 64-bit little-endian",
                caminho.display()
            )));
        }
        let e_type = u16::from_le_bytes([cabecalho[16], cabecalho[17]]);
        // ET_EXEC (2) ou ET_DYN (3, PIE).
        if e_type != 2 && e_type != 3 {
            return Err(ErroAtualizacao::PacoteInvalido(format!(
                "{} não é executável ELF (e_type={e_type})",
                caminho.display()
            )));
        }
        let e_machine = u16::from_le_bytes([cabecalho[18], cabecalho[19]]);
        // EM_X86_64 = 0x3e (62).
        if e_machine != 0x003e {
            return Err(ErroAtualizacao::PacoteInvalido(format!(
                "{} não é para arquitetura x86_64 (e_machine={e_machine:#x})",
                caminho.display()
            )));
        }
        Ok(())
    }
}

/// Validador para ambientes de teste isolados: aceita ELF `x86_64` válido ou script `#!`.
#[derive(Debug, Default, Clone, Copy)]
pub struct ValidadorExecutavel;

impl ValidadorBinario for ValidadorExecutavel {
    fn validar(&self, caminho: &Path) -> Result<(), ErroAtualizacao> {
        let mut f = File::open(caminho)?;
        let mut inicio = [0u8; 4];
        let n = f.read(&mut inicio)?;
        if n >= 2 && &inicio[..2] == b"#!" {
            return Ok(());
        }
        ValidadorElfLinux.validar(caminho)
    }
}

/// Extrai um arquivo `.tar.gz` para `destino` recusando symlinks, hardlinks,
/// travessia de diretórios, entradas fora da lista permitida e bombas gzip.
///
/// # Errors
///
/// Falha em caso de erro de leitura ou escrita, conteúdo inválido ou inseguro, limite
/// excedido ou ausência de arquivos obrigatórios.
pub fn extrair_pacote_seguro(
    arquivo_tar_gz: &Path,
    destino: &Path,
    limite_bytes: u64,
) -> Result<PacoteExtraido, ErroAtualizacao> {
    if destino.exists() {
        fs::remove_dir_all(destino)?;
    }
    garantir_diretorio(destino, 0o700)?;

    let resultado = extrair_interno(arquivo_tar_gz, destino, limite_bytes);
    if resultado.is_err() {
        let _ = fs::remove_dir_all(destino);
    }
    resultado
}

fn extrair_interno(
    arquivo_tar_gz: &Path,
    destino: &Path,
    limite_bytes: u64,
) -> Result<PacoteExtraido, ErroAtualizacao> {
    let arquivo = File::open(arquivo_tar_gz)?;
    let gzip = GzDecoder::new(BufReader::new(arquivo));
    let mut leitor = LimitadorLeitura {
        interno: gzip,
        restante: limite_bytes,
    };

    let mut pax_proximo = PaxOverrides::default();
    let mut gnu_nome_longo: Option<String> = None;
    let mut encontrados = BTreeSet::new();
    let mut hashes = BTreeMap::new();
    let mut cabecalho = [0u8; 512];

    loop {
        if !ler_bloco_ou_eof(&mut leitor, &mut cabecalho)? {
            break;
        }
        if cabecalho.iter().all(|&b| b == 0) {
            // Bloco final de tar; aceita blocos zerados remanescentes.
            break;
        }
        verificar_checksum_cabecalho(&cabecalho)?;

        let tipo = cabecalho[156];
        let tamanho_cabecalho = analisar_tamanho(&cabecalho[124..136])?;
        let tamanho = pax_proximo.tamanho.take().unwrap_or(tamanho_cabecalho);

        match tipo {
            b'x' => {
                let dados = ler_dados_limitados(&mut leitor, tamanho, 64 * 1024)?;
                pular_preenchimento(&mut leitor, tamanho)?;
                pax_proximo = analisar_pax(&dados)?;
            }
            b'g' => {
                let _ = ler_dados_limitados(&mut leitor, tamanho, 64 * 1024)?;
                pular_preenchimento(&mut leitor, tamanho)?;
            }
            b'L' => {
                let dados = ler_dados_limitados(&mut leitor, tamanho, 4096)?;
                pular_preenchimento(&mut leitor, tamanho)?;
                let bruto = dados.split(|&b| b == 0).next().unwrap_or(&dados);
                let nome = String::from_utf8(bruto.to_vec()).map_err(|_| {
                    ErroAtualizacao::PacoteInvalido("nome GNU longo não é UTF-8 válido".to_owned())
                })?;
                gnu_nome_longo = Some(nome);
            }
            b'5' => {
                let bruto = montar_nome_tar(
                    &cabecalho,
                    pax_proximo.caminho.take(),
                    gnu_nome_longo.take(),
                )?;
                validar_diretorio_tar(&bruto, tamanho)?;
            }
            b'0' | 0 => {
                let bruto = montar_nome_tar(
                    &cabecalho,
                    pax_proximo.caminho.take(),
                    gnu_nome_longo.take(),
                )?;
                let nome = validar_nome_entrada_tar(&bruto)?;
                if !encontrados.insert(nome.clone()) {
                    return Err(ErroAtualizacao::PacoteInvalido(format!(
                        "entrada duplicada no pacote tar: {nome}"
                    )));
                }
                let modo = if BINARIOS_EXECUTAVEIS.contains(&nome.as_str()) {
                    0o755
                } else {
                    0o644
                };
                let caminho_saida = destino.join(&nome);
                let hash = copiar_dados_para_arquivo(&mut leitor, &caminho_saida, tamanho, modo)?;
                pular_preenchimento(&mut leitor, tamanho)?;
                hashes.insert(nome, hash);
            }
            outro => {
                return Err(ErroAtualizacao::PacoteInvalido(format!(
                    "tipo de entrada tar não permitido ({outro:?}): somente arquivos comuns são aceitos"
                )));
            }
        }
    }

    for obrigatorio in ARQUIVOS_OBRIGATORIOS {
        if !encontrados.contains(obrigatorio) {
            return Err(ErroAtualizacao::PacoteInvalido(format!(
                "arquivo obrigatório ausente no pacote: {obrigatorio}"
            )));
        }
    }

    Ok(PacoteExtraido {
        dir: destino.to_path_buf(),
        hashes,
    })
}

#[derive(Default)]
struct PaxOverrides {
    caminho: Option<String>,
    tamanho: Option<u64>,
}

struct LimitadorLeitura<R> {
    interno: R,
    restante: u64,
}

impl<R: Read> Read for LimitadorLeitura<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.restante == 0 {
            let mut teste = [0u8; 1];
            if self.interno.read(&mut teste)? > 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "pacote excede o limite máximo descomprimido",
                ));
            }
            return Ok(0);
        }
        let max = usize::try_from(self.restante)
            .unwrap_or(usize::MAX)
            .min(buf.len());
        let n = self.interno.read(&mut buf[..max])?;
        self.restante -= n as u64;
        Ok(n)
    }
}

fn ler_bloco_ou_eof<R: Read>(
    leitor: &mut R,
    bloco: &mut [u8; 512],
) -> Result<bool, ErroAtualizacao> {
    let mut lido = 0;
    while lido < bloco.len() {
        match leitor.read(&mut bloco[lido..]) {
            Ok(0) if lido == 0 => return Ok(false),
            Ok(0) => {
                return Err(ErroAtualizacao::PacoteInvalido(
                    "cabeçalho tar truncado no fim do pacote".to_owned(),
                ));
            }
            Ok(n) => lido += n,
            Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                return Err(ErroAtualizacao::PacoteInvalido(e.to_string()));
            }
            Err(e) => return Err(ErroAtualizacao::Io(e)),
        }
    }
    Ok(true)
}

fn verificar_checksum_cabecalho(cabecalho: &[u8; 512]) -> Result<(), ErroAtualizacao> {
    let esperado = analisar_octal(&cabecalho[148..156])?;
    let mut soma_sem_sinal: u64 = 0;
    for (idx, &byte) in cabecalho.iter().enumerate() {
        let valor = if (148..156).contains(&idx) {
            b' '
        } else {
            byte
        };
        soma_sem_sinal += u64::from(valor);
    }
    if soma_sem_sinal != esperado {
        return Err(ErroAtualizacao::PacoteInvalido(format!(
            "checksum de cabeçalho tar inválido: esperado {esperado}, calculado {soma_sem_sinal}"
        )));
    }
    Ok(())
}

fn analisar_octal(campo: &[u8]) -> Result<u64, ErroAtualizacao> {
    let texto = std::str::from_utf8(campo)
        .map_err(|_| ErroAtualizacao::PacoteInvalido("campo octal tar inválido".to_owned()))?;
    let limpo = texto.trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    if limpo.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(limpo, 8).map_err(|_| {
        ErroAtualizacao::PacoteInvalido(format!("valor octal tar inválido: '{limpo}'"))
    })
}

fn analisar_tamanho(campo: &[u8]) -> Result<u64, ErroAtualizacao> {
    if !campo.is_empty() && (campo[0] & 0x80) != 0 {
        let mut acumulador = 0u64;
        for &b in &campo[1..] {
            acumulador = acumulador.checked_shl(8).ok_or_else(|| {
                ErroAtualizacao::PacoteInvalido("tamanho tar base-256 fora do limite".to_owned())
            })? | u64::from(b);
        }
        return Ok(acumulador);
    }
    analisar_octal(campo)
}

fn ler_dados_limitados<R: Read>(
    leitor: &mut R,
    tamanho: u64,
    maximo: u64,
) -> Result<Vec<u8>, ErroAtualizacao> {
    if tamanho > maximo {
        return Err(ErroAtualizacao::PacoteInvalido(format!(
            "metadado tar maior que o permitido ({tamanho} bytes)"
        )));
    }
    let cap = usize::try_from(tamanho).map_err(|_| {
        ErroAtualizacao::PacoteInvalido("tamanho de metadado tar incompatível".to_owned())
    })?;
    let mut buf = vec![0u8; cap];
    leitor.read_exact(&mut buf).map_err(|e| {
        if e.kind() == io::ErrorKind::InvalidData {
            ErroAtualizacao::PacoteInvalido(e.to_string())
        } else if e.kind() == io::ErrorKind::UnexpectedEof {
            ErroAtualizacao::PacoteInvalido("dados de metadado tar truncados".to_owned())
        } else {
            ErroAtualizacao::Io(e)
        }
    })?;
    Ok(buf)
}

fn copiar_dados_para_arquivo<R: Read>(
    leitor: &mut R,
    destino: &Path,
    tamanho: u64,
    modo: u32,
) -> Result<String, ErroAtualizacao> {
    let mut saida = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(modo)
        .open(destino)?;
    let mut hasher = Sha256::new();
    let mut restante = tamanho;
    let mut buf = [0u8; 8 * 1024];

    while restante > 0 {
        let pedir = usize::try_from(restante)
            .unwrap_or(buf.len())
            .min(buf.len());
        let lido = leitor.read(&mut buf[..pedir]).map_err(|e| {
            if e.kind() == io::ErrorKind::InvalidData {
                ErroAtualizacao::PacoteInvalido(e.to_string())
            } else {
                ErroAtualizacao::Io(e)
            }
        })?;
        if lido == 0 {
            return Err(ErroAtualizacao::PacoteInvalido(
                "arquivo truncado dentro do pacote tar".to_owned(),
            ));
        }
        saida.write_all(&buf[..lido])?;
        hasher.atualizar(&buf[..lido]);
        restante -= lido as u64;
    }
    saida.sync_all()?;
    Ok(hasher.finalizar_hex())
}

fn pular_preenchimento<R: Read>(leitor: &mut R, tamanho: u64) -> Result<(), ErroAtualizacao> {
    let resto = tamanho % 512;
    if resto == 0 {
        return Ok(());
    }
    let falta = usize::try_from(512 - resto).unwrap_or(0);
    let mut descarte = [0u8; 512];
    leitor.read_exact(&mut descarte[..falta]).map_err(|e| {
        if e.kind() == io::ErrorKind::InvalidData {
            ErroAtualizacao::PacoteInvalido(e.to_string())
        } else if e.kind() == io::ErrorKind::UnexpectedEof {
            ErroAtualizacao::PacoteInvalido("padding tar truncado".to_owned())
        } else {
            ErroAtualizacao::Io(e)
        }
    })?;
    Ok(())
}

fn montar_nome_tar(
    cabecalho: &[u8; 512],
    pax_caminho: Option<String>,
    gnu_nome_longo: Option<String>,
) -> Result<String, ErroAtualizacao> {
    if let Some(p) = pax_caminho {
        return Ok(p);
    }
    if let Some(g) = gnu_nome_longo {
        return Ok(g);
    }
    let nome = extrair_cstr(&cabecalho[0..100])?;
    let prefixo = extrair_cstr(&cabecalho[345..500])?;
    if prefixo.is_empty() {
        Ok(nome)
    } else {
        Ok(format!("{prefixo}/{nome}"))
    }
}

fn extrair_cstr(campo: &[u8]) -> Result<String, ErroAtualizacao> {
    let trecho = campo.split(|&b| b == 0).next().unwrap_or(campo);
    let s = std::str::from_utf8(trecho).map_err(|_| {
        ErroAtualizacao::PacoteInvalido("nome de arquivo no tar não é UTF-8 válido".to_owned())
    })?;
    Ok(s.to_owned())
}

fn analisar_pax(dados: &[u8]) -> Result<PaxOverrides, ErroAtualizacao> {
    let texto = std::str::from_utf8(dados).map_err(|_| {
        ErroAtualizacao::PacoteInvalido("cabeçalho PAX não é UTF-8 válido".to_owned())
    })?;
    let mut saida = PaxOverrides::default();
    for linha in texto.lines() {
        let Some((_, resto)) = linha.split_once(' ') else {
            continue;
        };
        let Some((chave, valor)) = resto.split_once('=') else {
            continue;
        };
        match chave {
            "path" => saida.caminho = Some(valor.to_owned()),
            "size" => {
                let parsed = valor.parse::<u64>().map_err(|_| {
                    ErroAtualizacao::PacoteInvalido(format!("tamanho PAX inválido: '{valor}'"))
                })?;
                saida.tamanho = Some(parsed);
            }
            _ => {}
        }
    }
    Ok(saida)
}

fn validar_diretorio_tar(bruto: &str, tamanho: u64) -> Result<(), ErroAtualizacao> {
    if tamanho != 0 {
        return Err(ErroAtualizacao::PacoteInvalido(
            "diretório no pacote tar com tamanho diferente de zero".to_owned(),
        ));
    }
    let limpo = bruto.trim_end_matches('/');
    if limpo == "." || limpo.is_empty() {
        return Ok(());
    }
    Err(ErroAtualizacao::PacoteInvalido(format!(
        "subdiretório não permitido no pacote tar: '{bruto}'"
    )))
}

fn validar_nome_entrada_tar(bruto: &str) -> Result<String, ErroAtualizacao> {
    if bruto.is_empty() || bruto.contains('\0') || bruto.contains('\\') {
        return Err(ErroAtualizacao::PacoteInvalido(format!(
            "nome de entrada inválido no pacote: '{bruto}'"
        )));
    }
    if bruto.starts_with('/') || bruto.contains("..") {
        return Err(ErroAtualizacao::PacoteInvalido(format!(
            "caminho inseguro no pacote tar: '{bruto}'"
        )));
    }
    let norm = bruto.strip_prefix("./").unwrap_or(bruto);
    if norm.contains('/') {
        return Err(ErroAtualizacao::PacoteInvalido(format!(
            "subdiretório não permitido no pacote tar: '{bruto}'"
        )));
    }
    if !ARQUIVOS_PERMITIDOS.contains(&norm) {
        return Err(ErroAtualizacao::PacoteInvalido(format!(
            "arquivo inesperado no pacote tar: '{norm}'"
        )));
    }
    Ok(norm.to_owned())
}

#[cfg(test)]
mod testes {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::GzEncoder;

    use super::*;

    fn construir_tar_bruto(entradas: &[(&str, u8, &[u8])]) -> Vec<u8> {
        let mut buf = Vec::new();
        for &(nome, tipo, dados) in entradas {
            let mut cab = [0u8; 512];
            let nome_bytes = nome.as_bytes();
            cab[..nome_bytes.len()].copy_from_slice(nome_bytes);
            cab[100..108].copy_from_slice(b"0000755\0");
            cab[108..116].copy_from_slice(b"0000000\0");
            cab[116..124].copy_from_slice(b"0000000\0");
            let tam = format!("{:011o}\0", dados.len());
            cab[124..136].copy_from_slice(tam.as_bytes());
            cab[136..148].copy_from_slice(b"00000000000\0");
            cab[148..156].fill(b' ');
            cab[156] = tipo;
            cab[257..263].copy_from_slice(b"ustar\0");
            cab[263..265].copy_from_slice(b"00");
            let soma: u32 = cab.iter().map(|&b| u32::from(b)).sum();
            let cks = format!("{soma:06o}\0 ");
            cab[148..156].copy_from_slice(cks.as_bytes());
            buf.extend_from_slice(&cab);
            buf.extend_from_slice(dados);
            let pad = (512 - (dados.len() % 512)) % 512;
            buf.extend(std::iter::repeat_n(0u8, pad));
        }
        buf.extend(std::iter::repeat_n(0u8, 1024));
        buf
    }

    fn escrever_tar_gz(caminho: &Path, entradas: &[(&str, u8, &[u8])]) {
        let tar_bytes = construir_tar_bruto(entradas);
        let f = File::create(caminho).expect("cria tar.gz");
        let mut gz = GzEncoder::new(f, Compression::default());
        gz.write_all(&tar_bytes).expect("escreve tar.gz");
        gz.finish().expect("finaliza gz");
    }

    fn temp_dir(sufixo: &str) -> PathBuf {
        let base =
            std::env::temp_dir().join(format!("agi-pacote-teste-{}-{sufixo}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("cria temp");
        base
    }

    #[test]
    fn extrai_pacote_valido_e_calcula_hashes() {
        let dir = temp_dir("valido");
        let tgz = dir.join("ok.tar.gz");
        let destino = dir.join("out");
        escrever_tar_gz(
            &tgz,
            &[
                ("./", b'5', b""),
                ("agi-daemon", b'0', b"#!/bin/sh\necho d\n"),
                ("agi-ui", b'0', b"#!/bin/sh\necho u\n"),
                ("agi", b'0', b"#!/bin/sh\necho c\n"),
                ("agi-daemon.service", b'0', b"[Unit]\n"),
                ("AGI.desktop", b'0', b"[Desktop Entry]\n"),
                ("agi.svg", b'0', b"<svg/>"),
            ],
        );

        let extraido = extrair_pacote_seguro(&tgz, &destino, LIMITE_PACOTE_DESCOMPRIMIDO_BYTES)
            .expect("extração válida");
        assert_eq!(extraido.hashes.len(), 6);
        assert!(destino.join("agi-daemon").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejeita_symlink_e_path_traversal_e_bomba_de_tamanho() {
        let dir = temp_dir("invalido");
        let dest = dir.join("out");

        let symlink_tgz = dir.join("symlink.tar.gz");
        escrever_tar_gz(&symlink_tgz, &[("agi-daemon", b'2', b"/etc/passwd")]);
        assert!(matches!(
            extrair_pacote_seguro(&symlink_tgz, &dest, LIMITE_PACOTE_DESCOMPRIMIDO_BYTES),
            Err(ErroAtualizacao::PacoteInvalido(_))
        ));

        let trav_tgz = dir.join("trav.tar.gz");
        escrever_tar_gz(&trav_tgz, &[("../agi-daemon", b'0', b"x")]);
        assert!(matches!(
            extrair_pacote_seguro(&trav_tgz, &dest, LIMITE_PACOTE_DESCOMPRIMIDO_BYTES),
            Err(ErroAtualizacao::PacoteInvalido(_))
        ));

        let grande_tgz = dir.join("bomba.tar.gz");
        escrever_tar_gz(&grande_tgz, &[("agi-daemon", b'0', &[b'A'; 4096])]);
        assert!(matches!(
            extrair_pacote_seguro(&grande_tgz, &dest, 1024),
            Err(ErroAtualizacao::PacoteInvalido(_))
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn validador_elf_aceita_binario_x86_64_e_recusa_script() {
        let dir = temp_dir("elf");
        let script = dir.join("script");
        fs::write(&script, b"#!/bin/sh\nexit 0\n").expect("escreve script");
        assert!(ValidadorExecutavel.validar(&script).is_ok());
        assert!(ValidadorElfLinux.validar(&script).is_err());

        let mut elf = [0u8; 20];
        elf[0..4].copy_from_slice(b"\x7fELF");
        elf[4] = 2;
        elf[5] = 1;
        elf[16..18].copy_from_slice(&3u16.to_le_bytes());
        elf[18..20].copy_from_slice(&0x003eu16.to_le_bytes());
        let elf_path = dir.join("bin");
        fs::write(&elf_path, elf).expect("escreve elf");
        assert!(ValidadorElfLinux.validar(&elf_path).is_ok());

        // Arquitetura errada (AArch64 = 0x00b7).
        elf[18..20].copy_from_slice(&0x00b7u16.to_le_bytes());
        let arm_path = dir.join("arm");
        fs::write(&arm_path, elf).expect("escreve arm");
        assert!(ValidadorElfLinux.validar(&arm_path).is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
