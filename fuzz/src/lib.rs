use agi_protocolo::Comando;

#[must_use]
pub fn comandos_iguais(a: &Comando, b: &Comando) -> bool {
    match (a, b) {
        (Comando::Assinar { desde: desde_a }, Comando::Assinar { desde: desde_b }) => {
            desde_a == desde_b
        }
        (
            Comando::EnviarPedido {
                comando: comando_a,
                thread: thread_a,
                texto: texto_a,
            },
            Comando::EnviarPedido {
                comando: comando_b,
                thread: thread_b,
                texto: texto_b,
            },
        ) => comando_a == comando_b && thread_a == thread_b && texto_a == texto_b,
        (
            Comando::Decidir {
                comando: comando_a,
                aprovacao: aprovacao_a,
                decisao: decisao_a,
            },
            Comando::Decidir {
                comando: comando_b,
                aprovacao: aprovacao_b,
                decisao: decisao_b,
            },
        ) => comando_a == comando_b && aprovacao_a == aprovacao_b && decisao_a == decisao_b,
        (
            Comando::Interromper {
                comando: comando_a,
                thread: thread_a,
            },
            Comando::Interromper {
                comando: comando_b,
                thread: thread_b,
            },
        ) => comando_a == comando_b && thread_a == thread_b,
        _ => false,
    }
}
