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
