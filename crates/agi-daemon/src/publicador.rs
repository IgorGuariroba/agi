//! Ponto único por onde eventos entram no [`Diario`] com o daemon rodando: o
//! Provedor anexa, a UI decide, e cada evento persistido é publicado aos
//! assinantes (ADR 0010: sempre persistido antes de publicado).

use std::collections::VecDeque;
use std::sync::{Arc, Weak};

use agi_protocolo::{AprovacaoId, ComandoId, CorpoEvento, Decisao, Evento, Sequencia, ThreadId};
use tokio::sync::{Mutex, broadcast};

use crate::diario::{Diario, ErroDiario, Resultado};

/// Eventos em trânsito por assinante antes de ele cair para o replay do diário.
pub const CAPACIDADE_PADRAO: usize = 1024;

/// Handle clonável para o diário compartilhado.
#[derive(Debug, Clone)]
pub struct Publicador {
    estado: Arc<Estado>,
}

#[derive(Debug)]
struct Estado {
    diario: Mutex<Diario>,
    /// Só recebe `send` com o lock do diário seguro: quem se inscreve com o
    /// lock seguro vê cada evento novo exatamente uma vez (replay ou canal).
    novos: broadcast::Sender<Evento>,
}

impl Publicador {
    #[must_use]
    pub fn new(diario: Diario) -> Self {
        Self::com_capacidade(diario, CAPACIDADE_PADRAO)
    }

    /// `capacidade` é o tamanho do canal por assinante; acima dele, o
    /// assinante lento é reposto pelo diário.
    #[must_use]
    pub fn com_capacidade(diario: Diario, capacidade: usize) -> Self {
        let (novos, _) = broadcast::channel(capacidade.max(1));
        Self {
            estado: Arc::new(Estado {
                diario: Mutex::new(diario),
                novos,
            }),
        }
    }

    /// Persiste e publica um evento.
    pub async fn anexar(
        &self,
        thread: ThreadId,
        corpo: CorpoEvento,
    ) -> Result<Sequencia, ErroDiario> {
        let mut diario = self.estado.diario.lock().await;
        let seq = diario.anexar(thread, corpo)?;
        self.publicar(&diario, seq);
        Ok(seq)
    }

    /// Decide uma aprovação; só a primeira decisão é persistida e publicada.
    pub async fn decidir(
        &self,
        comando: ComandoId,
        aprovacao: &AprovacaoId,
        decisao: Decisao,
    ) -> Result<Resultado, ErroDiario> {
        let mut diario = self.estado.diario.lock().await;
        let resultado = diario.decidir(comando, aprovacao, decisao)?;
        if let Resultado::Registrada(seq) = resultado {
            self.publicar(&diario, seq);
        }
        Ok(resultado)
    }

    /// Histórico depois de `desde` seguido dos eventos novos, sem lacuna nem duplicata.
    pub async fn assinar(&self, desde: Sequencia) -> Assinatura {
        let diario = self.estado.diario.lock().await;
        Assinatura {
            estado: Arc::downgrade(&self.estado),
            novos: self.estado.novos.subscribe(),
            fila: diario.desde(desde).into(),
            ultima: desde,
        }
    }

    fn publicar(&self, diario: &Diario, seq: Sequencia) {
        for ev in diario.desde(Sequencia(seq.0 - 1)) {
            // Sem assinantes, `send` falha; o evento já está no diário.
            let _ = self.estado.novos.send(ev);
        }
    }
}

/// Fluxo de eventos de uma assinatura.
///
/// Guarda só uma referência fraca ao estado: quando o último [`Publicador`]
/// sai, o canal fecha, a assinatura entrega o que restou e termina.
#[derive(Debug)]
pub struct Assinatura {
    estado: Weak<Estado>,
    novos: broadcast::Receiver<Evento>,
    fila: VecDeque<Evento>,
    ultima: Sequencia,
}

impl Assinatura {
    /// Próximo evento em ordem; `None` depois que o último publicador saiu e o
    /// restante foi entregue.
    ///
    /// Seguro para `tokio::select!`: um evento só sai da fila quando é
    /// devolvido, e uma lacuna (assinante lento, `Lagged`) é detectada pela
    /// sequência e reposta pelo diário.
    pub async fn proximo(&mut self) -> Option<Evento> {
        loop {
            if let Some(ev) = self.fila.front() {
                if ev.seq.0 <= self.ultima.0 {
                    self.fila.pop_front();
                    continue;
                }
                if ev.seq.0 == self.ultima.0 + 1 {
                    self.ultima = ev.seq;
                    return self.fila.pop_front();
                }
                // Lacuna: repõe tudo depois do último enviado a partir do diário.
                // Sem publicador não há diário de onde buscar: a assinatura termina.
                let estado = self.estado.upgrade()?;
                let repostos = estado.diario.lock().await.desde(self.ultima);
                self.fila = repostos.into();
                continue;
            }
            match self.novos.recv().await {
                Ok(ev) => self.fila.push_back(ev),
                // A lacuna aparece no próximo evento recebido e é reposta acima.
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }
}
