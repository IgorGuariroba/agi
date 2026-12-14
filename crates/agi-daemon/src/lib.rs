//! Núcleo do daemon de usuário (ADR 0005), separado do binário para ser testável.

pub mod caminhos;
pub mod diario;
pub mod inicio;
pub mod notificacao;
pub mod ouvinte;
pub mod provedor;
pub mod publicador;
pub mod servidor;
pub mod turnos;

// Um fork concorrente pode herdar a descrição de arquivo até o exec. Fechar
// só nosso descritor deixaria o flock ativo nesse intervalo. Cada guarda é
// criada apenas depois de adquirir a trava, sem compartilhar sua propriedade.
#[derive(Debug)]
struct Trava(std::fs::File);

impl Drop for Trava {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}
