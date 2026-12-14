//! Cenários locais, sem depender de rede ou de agentes instalados.
#![expect(
    clippy::expect_used,
    reason = "uma entrada inválida deve interromper a medição"
)]

#[path = "../tests/apoio/historico.rs"]
mod historico;

use agi_daemon::{diario::Diario, publicador::Publicador};
use agi_protocolo::{
    Anexo, CorpoEvento, Evento, Sequencia, ThreadId, anexo::validar_anexos, codificar, decodificar,
};
use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use std::{hint::black_box, time::Duration};

fn texto() -> CorpoEvento {
    CorpoEvento::TextoParcial {
        texto: "Resultado da análise. ".repeat(32),
    }
}

fn protocolo(c: &mut Criterion) {
    let evento = Evento {
        seq: Sequencia(1),
        thread: ThreadId("t".into()),
        corpo: texto(),
    };
    let linha = codificar(&evento).expect("evento");
    c.bench_function("codificar", |b| {
        b.iter(|| codificar(black_box(&evento)).expect("codifica"));
    });
    c.bench_function("decodificar", |b| {
        b.iter(|| decodificar::<Evento>(black_box(&linha)).expect("decodifica"));
    });
    let mut bytes = vec![0; 1024 * 1024];
    bytes[..5].copy_from_slice(b"%PDF-");
    let anexos = [Anexo::novo("documento.pdf".into(), &bytes).expect("anexo")];
    c.bench_function("validar_anexo_1MiB", |b| {
        b.iter(|| validar_anexos(black_box(&anexos)).expect("valida"));
    });
}

fn diario(c: &mut Criterion) {
    let dir = tempfile::tempdir().expect("diretório");
    let mut db = Diario::abrir(&dir.path().join("historico.sqlite3")).expect("banco");
    for _ in 0..1000 {
        db.anexar(ThreadId("t".into()), texto()).expect("histórico");
    }
    c.bench_function("replay_1000", |b| {
        b.iter(|| db.desde(Sequencia(0)).expect("replay"));
    });
    c.bench_function("commit_sqlite", |b| {
        b.iter(|| db.anexar(ThreadId("t".into()), texto()).expect("commit"));
    });
}

fn distribuir(c: &mut Criterion) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .build()
        .expect("runtime");
    c.bench_function("distribuir_16", |b| {
        b.iter_batched(
            || {
                rt.block_on(async {
                    let p = Publicador::new(Diario::em_memoria().expect("banco"));
                    let mut assinaturas = Vec::new();
                    for _ in 0..16 {
                        assinaturas.push(p.assinar(Sequencia(0)).await.expect("assina"));
                    }
                    (p, assinaturas)
                })
            },
            |(p, mut assinaturas)| {
                rt.block_on(async move {
                    p.anexar(ThreadId("t".into()), texto())
                        .await
                        .expect("publica");
                    for a in &mut assinaturas {
                        black_box(a.proximo().await.expect("fluxo").expect("evento"));
                    }
                    (p, assinaturas)
                })
            },
            BatchSize::PerIteration,
        );
    });
}

fn interface(c: &mut Criterion) {
    for n in [100, 1000, 10000] {
        let mut tela = historico::Historico::novo(n);
        c.bench_function(&format!("quadro_{n}"), |b| b.iter(|| tela.quadro()));
    }
}

criterion_group! {
    name = medidas;
    config = Criterion::default().sample_size(20).warm_up_time(Duration::from_millis(500)).measurement_time(Duration::from_secs(2));
    targets = protocolo, diario, distribuir, interface
}
criterion_main!(medidas);
