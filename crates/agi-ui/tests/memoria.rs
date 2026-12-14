//! Binário com um único teste para isolar o contador global de alocações.
#[path = "apoio/historico.rs"]
mod historico;

use stats_alloc::{INSTRUMENTED_SYSTEM, Region, StatsAlloc};
use std::alloc::System;

#[global_allocator]
static ALOCADOR: &StatsAlloc<System> = &INSTRUMENTED_SYSTEM;

fn bytes_por_quadro(tela: &mut historico::Historico) -> usize {
    tela.quadro();
    let periodo = Region::new(ALOCADOR);
    for _ in 0..3 {
        tela.quadro();
    }
    periodo.change().bytes_allocated / 3
}

#[test]
fn quadro_nao_copia_diffs_recolhidos() {
    let mut tela = historico::Historico::novo(100);
    let thread = tela
        .app
        .estado_mut()
        .threads
        .values_mut()
        .next()
        .expect("conversa");
    for turno in &mut thread.turnos {
        turno.diff = "x".into();
    }
    let pequeno = bytes_por_quadro(&mut tela);
    let thread = tela
        .app
        .estado_mut()
        .threads
        .values_mut()
        .next()
        .expect("conversa");
    for turno in &mut thread.turnos {
        turno.diff = "x".repeat(64 * 1024);
    }
    let grande = bytes_por_quadro(&mut tela);
    // Os mesmos cabeçalhos continuam visíveis. Clonar o histórico gastaria
    // mais 6,25 MiB por quadro. Tolera até 512 KiB de variação dos caches.
    assert!(
        grande <= pequeno + 512 * 1024,
        "bytes/quadro: {pequeno} -> {grande}"
    );
}
