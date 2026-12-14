//! Implementação segura em Rust puro do resumo criptográfico SHA-256 (FIPS 180-4)
//! e verificação de arquivos `.sha256`.

use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::Path;

use crate::erro::ErroAtualizacao;

const K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

const H0: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

/// Calculador incremental de SHA-256 sem dependências externas nem `unsafe`.
#[derive(Debug, Clone)]
pub struct Sha256 {
    estado: [u32; 8],
    bloco: [u8; 64],
    tamanho_bloco: usize,
    total_bits: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    /// Inicia um novo calculador SHA-256 vazio.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            estado: H0,
            bloco: [0; 64],
            tamanho_bloco: 0,
            total_bits: 0,
        }
    }

    /// Alimenta mais bytes no cálculo do resumo.
    pub fn atualizar(&mut self, dados: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((dados.len() as u64) * 8);
        let mut cursor = dados;

        if self.tamanho_bloco > 0 {
            let falta = 64 - self.tamanho_bloco;
            if cursor.len() < falta {
                self.bloco[self.tamanho_bloco..self.tamanho_bloco + cursor.len()]
                    .copy_from_slice(cursor);
                self.tamanho_bloco += cursor.len();
                return;
            }
            self.bloco[self.tamanho_bloco..64].copy_from_slice(&cursor[..falta]);
            let bloco = self.bloco;
            self.comprimir(&bloco);
            self.tamanho_bloco = 0;
            cursor = &cursor[falta..];
        }

        while cursor.len() >= 64 {
            let mut bloco = [0u8; 64];
            bloco.copy_from_slice(&cursor[..64]);
            self.comprimir(&bloco);
            cursor = &cursor[64..];
        }

        if !cursor.is_empty() {
            self.bloco[..cursor.len()].copy_from_slice(cursor);
            self.tamanho_bloco = cursor.len();
        }
    }

    /// Finaliza o cálculo devolvendo os 32 bytes do digest.
    #[must_use]
    pub fn finalizar(mut self) -> [u8; 32] {
        self.bloco[self.tamanho_bloco] = 0x80;
        self.tamanho_bloco += 1;

        if self.tamanho_bloco > 56 {
            self.bloco[self.tamanho_bloco..64].fill(0);
            let bloco = self.bloco;
            self.comprimir(&bloco);
            self.tamanho_bloco = 0;
        }

        self.bloco[self.tamanho_bloco..56].fill(0);
        self.bloco[56..64].copy_from_slice(&self.total_bits.to_be_bytes());
        let bloco = self.bloco;
        self.comprimir(&bloco);

        let mut saida = [0u8; 32];
        for (i, palavra) in self.estado.iter().enumerate() {
            saida[i * 4..i * 4 + 4].copy_from_slice(&palavra.to_be_bytes());
        }
        saida
    }

    /// Finaliza e devolve o digest em hexadecimal minúsculo (64 caracteres).
    #[must_use]
    pub fn finalizar_hex(self) -> String {
        para_hex(&self.finalizar())
    }

    fn comprimir(&mut self, bloco: &[u8; 64]) {
        let mut palavras = [0u32; 64];
        for (i, parte) in bloco.as_chunks::<4>().0.iter().enumerate() {
            palavras[i] = u32::from_be_bytes(*parte);
        }
        for i in 16..64 {
            let rot0 = palavras[i - 15].rotate_right(7)
                ^ palavras[i - 15].rotate_right(18)
                ^ (palavras[i - 15] >> 3);
            let rot1 = palavras[i - 2].rotate_right(17)
                ^ palavras[i - 2].rotate_right(19)
                ^ (palavras[i - 2] >> 10);
            palavras[i] = palavras[i - 16]
                .wrapping_add(rot0)
                .wrapping_add(palavras[i - 7])
                .wrapping_add(rot1);
        }

        let mut reg = self.estado;
        for i in 0..64 {
            let s1 = reg[4].rotate_right(6) ^ reg[4].rotate_right(11) ^ reg[4].rotate_right(25);
            let ch = (reg[4] & reg[5]) ^ ((!reg[4]) & reg[6]);
            let temp1 = reg[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(palavras[i]);
            let s0 = reg[0].rotate_right(2) ^ reg[0].rotate_right(13) ^ reg[0].rotate_right(22);
            let maj = (reg[0] & reg[1]) ^ (reg[0] & reg[2]) ^ (reg[1] & reg[2]);
            let temp2 = s0.wrapping_add(maj);

            reg[7] = reg[6];
            reg[6] = reg[5];
            reg[5] = reg[4];
            reg[4] = reg[3].wrapping_add(temp1);
            reg[3] = reg[2];
            reg[2] = reg[1];
            reg[1] = reg[0];
            reg[0] = temp1.wrapping_add(temp2);
        }

        for (slot, delta) in self.estado.iter_mut().zip(reg) {
            *slot = slot.wrapping_add(delta);
        }
    }
}

/// Calcula o SHA-256 em hexadecimal minúsculo de um slice em memória.
#[must_use]
pub fn sha256_bytes(dados: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.atualizar(dados);
    hasher.finalizar_hex()
}

/// Calcula o SHA-256 em hexadecimal minúsculo lendo o arquivo em blocos de 8 KiB.
///
/// # Errors
///
/// Falha se o arquivo não puder ser aberto ou lido até o fim.
pub fn sha256_arquivo(caminho: &Path) -> Result<String, ErroAtualizacao> {
    let arquivo = File::open(caminho)?;
    let mut leitor = BufReader::new(arquivo);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 8 * 1024];
    loop {
        let n = leitor.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.atualizar(&buf[..n]);
    }
    Ok(hasher.finalizar_hex())
}

/// Extrai o hash SHA-256 esperado (em minúsculas) e valida o nome de arquivo informado
/// no arquivo `.sha256` padrão do GNU `sha256sum`.
///
/// # Errors
///
/// Falha se o checksum estiver ausente ou malformado ou se o nome informado não
/// corresponder ao esperado.
pub fn analisar_arquivo_sha256(
    conteudo: &str,
    nome_esperado: Option<&str>,
) -> Result<String, ErroAtualizacao> {
    let primeira = conteudo
        .lines()
        .find(|l| !l.trim().is_empty())
        .ok_or_else(|| ErroAtualizacao::ChecksumInvalido("arquivo .sha256 vazio".to_owned()))?;

    let mut partes = primeira.splitn(2, char::is_whitespace);
    let hash_bruto = partes.next().unwrap_or("").trim();
    let resto = partes.next().unwrap_or("").trim();

    if hash_bruto.len() != 64 || !hash_bruto.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ErroAtualizacao::ChecksumInvalido(format!(
            "hash SHA-256 malformado: '{hash_bruto}'"
        )));
    }

    if let Some(esperado) = nome_esperado {
        if resto.is_empty() {
            return Err(ErroAtualizacao::ChecksumInvalido(
                "arquivo .sha256 sem nome do arquivo correspondente".to_owned(),
            ));
        }
        let nome_no_arquivo = resto.trim_start_matches('*');
        let nome_base = Path::new(nome_no_arquivo)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(nome_no_arquivo);
        if nome_base != esperado {
            return Err(ErroAtualizacao::ChecksumInvalido(format!(
                "nome no .sha256 ('{nome_no_arquivo}') diverge de '{esperado}'"
            )));
        }
    }

    Ok(hash_bruto.to_ascii_lowercase())
}

/// Verifica um arquivo local contra o conteúdo de seu `.sha256`, devolvendo o hash validado.
///
/// # Errors
///
/// Falha ao ler os arquivos, interpretar o checksum ou detectar divergência no hash
/// calculado.
pub fn verificar_arquivo_sha256(
    arquivo: &Path,
    caminho_sha256: &Path,
) -> Result<String, ErroAtualizacao> {
    let conteudo_sha = fs::read_to_string(caminho_sha256)?;
    let esperado_nome = arquivo.file_name().and_then(|n| n.to_str());
    let esperado = analisar_arquivo_sha256(&conteudo_sha, esperado_nome)?;
    let real = sha256_arquivo(arquivo)?;
    if !comparacao_constante(real.as_bytes(), esperado.as_bytes()) {
        return Err(ErroAtualizacao::ChecksumInvalido(format!(
            "esperado {esperado}, obtido {real} para {}",
            arquivo.display()
        )));
    }
    Ok(real)
}

fn para_hex(bytes: &[u8]) -> String {
    const TABELA: &[u8; 16] = b"0123456789abcdef";
    let mut saida = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        saida.push(char::from(TABELA[usize::from(b >> 4)]));
        saida.push(char::from(TABELA[usize::from(b & 0x0f)]));
    }
    saida
}

fn comparacao_constante(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn vetores_oficiais_fips_180_4() {
        assert_eq!(
            sha256_bytes(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_bytes(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );

        let mut longo = Sha256::new();
        for _ in 0..10_000 {
            longo.atualizar(&[b'a'; 100]);
        }
        assert_eq!(
            longo.finalizar_hex(),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn rejeita_nome_divergente_ou_hash_invalido_no_arquivo_sha256() {
        let linha =
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  outro.tar.gz\n";
        assert!(analisar_arquivo_sha256(linha, Some("agi.tar.gz")).is_err());
        assert!(analisar_arquivo_sha256("1234  agi.tar.gz", Some("agi.tar.gz")).is_err());
        assert_eq!(
            analisar_arquivo_sha256(
                "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD *agi.tar.gz\n",
                Some("agi.tar.gz")
            )
            .expect("válido"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
