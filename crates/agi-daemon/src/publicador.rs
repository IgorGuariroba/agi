//! Ponto único por onde eventos entram no [`Diario`] com o daemon rodando: o
//! Provedor anexa, a UI decide, e cada evento persistido é publicado aos
//! assinantes (ADR 0010: sempre persistido antes de publicado).

use std::collections::VecDeque;
use std::sync::Arc;

use agi_protocolo::{
    AprovacaoId, ComandoId, CorpoEvento, Decisao, EdicaoHarness, Evento, RegistroEdicaoHarness,
    Sequencia, ThreadId,
};
use tokio::sync::{Mutex, OwnedMutexGuard, broadcast};

use crate::diario::{
    Diario, ErroDiario, ErroEdicaoHarness, OpcoesTurno, ProvedorId, Resultado, SessaoCliId,
};

/// Eventos em trânsito por assinante antes de ele cair para o replay do diário.
pub const CAPACIDADE_PADRAO: usize = 1024;

/// Handle clonável para o diário compartilhado. O canal fecha quando o
/// último `Publicador` (último `Sender`) sai.
#[derive(Debug, Clone)]
pub struct Publicador {
    diario: Arc<Mutex<Diario>>,
    /// Só recebe `send` com o lock do diário seguro: quem se inscreve com o
    /// lock seguro vê cada evento novo exatamente uma vez (replay ou canal).
    novos: broadcast::Sender<Evento>,
}

// Espera a vez no executor assíncrono, sem ocupar uma thread do pool por
// operação enfileirada. A guarda acompanha a E/S mesmo se o chamador desistir.
async fn no_diario<T, E>(
    diario: &Arc<Mutex<Diario>>,
    operacao: impl FnOnce(OwnedMutexGuard<Diario>) -> Result<T, E> + Send + 'static,
) -> Result<T, E>
where
    T: Send + 'static,
    E: From<ErroDiario> + Send + 'static,
{
    let guarda = Arc::clone(diario).lock_owned().await;
    tokio::task::spawn_blocking(move || operacao(guarda))
        .await
        .map_err(|erro| ErroDiario::Io(std::io::Error::other(erro)))?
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
            diario: Arc::new(Mutex::new(diario)),
            novos,
        }
    }

    /// Persiste e publica um evento.
    ///
    /// # Errors
    ///
    /// Propaga os erros de validação e gravação de [`Diario::anexar`].
    pub async fn anexar(
        &self,
        thread: ThreadId,
        corpo: CorpoEvento,
    ) -> Result<Sequencia, ErroDiario> {
        let novos = self.novos.clone();
        no_diario(&self.diario, move |mut diario| {
            let evento = diario.anexar_confirmado(thread, corpo)?;
            let seq = evento.seq;
            let _ = novos.send(evento);
            Ok(seq)
        })
        .await
    }

    /// Decide uma aprovação; só a primeira decisão é persistida e publicada.
    ///
    /// # Errors
    ///
    /// Propaga os erros de aprovação e gravação de [`Diario::decidir`].
    pub async fn decidir(
        &self,
        comando: ComandoId,
        aprovacao: &AprovacaoId,
        decisao: Decisao,
    ) -> Result<Resultado, ErroDiario> {
        let aprovacao = aprovacao.clone();
        let novos = self.novos.clone();
        no_diario(&self.diario, move |mut diario| {
            let resultado = match diario.decidir_confirmado(comando, &aprovacao, decisao)? {
                Some(evento) => {
                    let seq = evento.seq;
                    let _ = novos.send(evento);
                    Resultado::Registrada(seq)
                }
                None => Resultado::Repetida,
            };
            Ok(resultado)
        })
        .await
    }

    /// Histórico depois de `desde` (lido do SQLite) seguido dos eventos
    /// novos, sem lacuna nem duplicata.
    ///
    /// # Errors
    ///
    /// Falha se o diário não puder fornecer os eventos posteriores à sequência solicitada.
    pub async fn assinar(&self, desde: Sequencia) -> Result<Assinatura, ErroDiario> {
        self.assinar_com_intervalo(desde, async {}).await
    }

    /// Copia o histórico e se inscreve no canal com o lock do diário seguro
    /// nas duas etapas. `intervalo` roda entre elas: costura para o teste
    /// forçar uma publicação concorrente exatamente nessa janela.
    async fn assinar_com_intervalo(
        &self,
        desde: Sequencia,
        intervalo: impl Future<Output = ()>,
    ) -> Result<Assinatura, ErroDiario> {
        let (diario, historico) = no_diario(&self.diario, move |diario| {
            let historico = diario.desde(desde)?;
            Ok::<_, ErroDiario>((diario, historico))
        })
        .await?;
        intervalo.await;
        let novos = self.novos.subscribe();
        drop(diario);
        Ok(Assinatura {
            diario: Arc::clone(&self.diario),
            novos,
            fila: historico.into(),
            ultima: desde,
            encerrada: false,
        })
    }

    /// Há alguma UI assinando o fluxo de eventos agora?
    #[must_use]
    pub fn tem_assinantes(&self) -> bool {
        self.novos.receiver_count() > 0
    }

    /// Histórico completo persistido, em ordem de sequência.
    ///
    /// # Errors
    ///
    /// Falha se não for possível ler ou decodificar o histórico do diário.
    pub async fn historico(&self) -> Result<Vec<Evento>, ErroDiario> {
        no_diario(&self.diario, move |diario| diario.desde(Sequencia(0))).await
    }

    pub(crate) async fn contexto_troca(
        &self,
        thread: &ThreadId,
        atual: &agi_protocolo::Destino,
    ) -> Result<Option<(agi_protocolo::Destino, String)>, ErroDiario> {
        let thread = thread.clone();
        let atual = atual.clone();
        no_diario(&self.diario, move |diario| {
            diario.contexto_troca(&thread, &atual)
        })
        .await
    }

    pub(crate) async fn ja_decidida(&self, id: &AprovacaoId) -> bool {
        self.diario.lock().await.ja_decidida(id)
    }

    /// Sequência do último evento persistido.
    pub async fn ultima(&self) -> Sequencia {
        self.diario.lock().await.ultima()
    }

    /// Guarda o id de sessão do CLI do Provedor na Thread, só para o
    /// `--resume` (ADR 0008).
    ///
    /// # Errors
    ///
    /// Falha se o diário não puder salvar a sessão do provedor para a thread.
    pub async fn guardar_sessao_cli(
        &self,
        thread: &ThreadId,
        provedor: &ProvedorId,
        sessao: &SessaoCliId,
    ) -> Result<(), ErroDiario> {
        let thread = thread.clone();
        let provedor = provedor.clone();
        let sessao = sessao.clone();
        no_diario(&self.diario, move |mut diario| {
            diario.guardar_sessao_cli(&thread, &provedor, &sessao)
        })
        .await
    }

    /// Importa uma Thread feita fora do AGI e publica os eventos dela.
    ///
    /// # Errors
    ///
    /// Propaga os erros de [`Diario::importar_thread`].
    pub async fn importar_thread(
        &self,
        thread: ThreadId,
        provedor: ProvedorId,
        sessao: SessaoCliId,
        corpos: Vec<CorpoEvento>,
    ) -> Result<(), ErroDiario> {
        let novos = self.novos.clone();
        no_diario(&self.diario, move |mut diario| {
            for evento in diario.importar_thread(&thread, &provedor, &sessao, corpos)? {
                let _ = novos.send(evento);
            }
            Ok(())
        })
        .await
    }

    /// Guarda **Modelo** e **Esforço** do **Turno** que vai começar.
    ///
    /// # Errors
    ///
    /// Falha se o diário não puder salvar as opções do turno.
    pub async fn guardar_opcoes_turno(
        &self,
        thread: &ThreadId,
        opcoes: &OpcoesTurno,
    ) -> Result<(), ErroDiario> {
        let thread = thread.clone();
        let opcoes = opcoes.clone();
        no_diario(&self.diario, move |mut diario| {
            diario.guardar_opcoes_turno(&thread, &opcoes)
        })
        .await
    }

    /// Opções do último **Turno** da Thread.
    ///
    /// # Errors
    ///
    /// Falha se o diário não puder consultar as opções do turno.
    pub async fn opcoes_turno(&self, thread: &ThreadId) -> Result<OpcoesTurno, ErroDiario> {
        let thread = thread.clone();
        no_diario(&self.diario, move |diario| diario.opcoes_turno(&thread)).await
    }

    /// Id de sessão do CLI do Provedor guardado para a Thread, se houver.
    ///
    /// # Errors
    ///
    /// Falha se o diário não puder consultar a sessão do provedor.
    pub async fn sessao_cli(
        &self,
        thread: &ThreadId,
        provedor: &ProvedorId,
    ) -> Result<Option<SessaoCliId>, ErroDiario> {
        let thread = thread.clone();
        let provedor = provedor.clone();
        no_diario(&self.diario, move |diario| {
            diario.sessao_cli(&thread, &provedor)
        })
        .await
    }

    /// Valida e persiste uma tentativa de edição de harness fora do diário de Eventos.
    ///
    /// # Errors
    ///
    /// Propaga os erros de validação e gravação de [`Diario::registrar_edicao_harness`].
    pub async fn registrar_edicao_harness(
        &self,
        registro: &EdicaoHarness,
    ) -> Result<u64, ErroEdicaoHarness> {
        let registro = registro.clone();
        no_diario(&self.diario, move |mut diario| {
            diario.registrar_edicao_harness(&registro)
        })
        .await
    }

    /// Lê uma página do histórico de edições de harness (ver
    /// [`Diario::edicoes_harness`]).
    ///
    /// # Errors
    ///
    /// Propaga os erros de filtro e consulta de [`Diario::edicoes_harness`].
    pub async fn edicoes_harness(
        &self,
        problema_id: Option<&str>,
        split: Option<&str>,
        depois_de: u64,
    ) -> Result<(Vec<RegistroEdicaoHarness>, bool), ErroEdicaoHarness> {
        let problema_id = problema_id.map(str::to_owned);
        let split = split.map(str::to_owned);
        no_diario(&self.diario, move |diario| {
            diario.edicoes_harness(problema_id.as_deref(), split.as_deref(), depois_de)
        })
        .await
    }

    /// Diário compartilhado, para os testes do crate ligarem as costuras.
    #[cfg(test)]
    pub(crate) fn diario(&self) -> &Arc<Mutex<Diario>> {
        &self.diario
    }
}

/// Fluxo de eventos de uma assinatura.
///
/// Guarda o diário (referência forte) para buscar o que o canal descartou
/// mesmo depois que o último [`Publicador`] saiu: aí o canal fecha, a
/// assinatura entrega tudo o que falta do diário e só então termina. O diário
/// (e o lock do arquivo) vive enquanto houver assinatura.
#[derive(Debug)]
pub struct Assinatura {
    diario: Arc<Mutex<Diario>>,
    novos: broadcast::Receiver<Evento>,
    fila: VecDeque<Evento>,
    ultima: Sequencia,
    /// Canal fechado: depois de esvaziar a fila, a assinatura termina.
    encerrada: bool,
}

impl Assinatura {
    /// Sequência do último evento entregue (ou o `desde` da assinatura).
    #[must_use]
    pub fn ultima(&self) -> Sequencia {
        self.ultima
    }

    /// Próximo evento em ordem; `Ok(None)` depois que o último publicador
    /// saiu e o restante foi entregue.
    ///
    /// Seguro para `tokio::select!`: um evento só sai da fila quando é
    /// devolvido, e uma lacuna (assinante lento, `Lagged`) é detectada pela
    /// sequência e reposta pelo diário. Se esse replay falha, devolve o erro:
    /// sem ler o diário não há como fechar a lacuna, e quem serve a UI fecha a
    /// conexão para ela reassinar a partir da última sequência que aplicou.
    ///
    /// # Errors
    ///
    /// Falha se o diário não puder repor os eventos ausentes em uma lacuna da assinatura.
    pub async fn proximo(&mut self) -> Result<Option<Evento>, ErroDiario> {
        loop {
            if let Some(ev) = self.fila.front() {
                if ev.seq.0 <= self.ultima.0 {
                    self.fila.pop_front();
                    continue;
                }
                if ev.seq.0 == self.ultima.0 + 1 {
                    self.ultima = ev.seq;
                    return Ok(self.fila.pop_front());
                }
                // Lacuna: repõe tudo depois do último enviado a partir do diário.
                let ultima = self.ultima;
                let repostos = no_diario(&self.diario, move |diario| diario.desde(ultima)).await?;
                self.fila = repostos.into();
                continue;
            }
            if self.encerrada {
                return Ok(None);
            }
            match self.novos.recv().await {
                Ok(ev) => self.fila.push_back(ev),
                // A lacuna aparece no próximo evento recebido e é reposta acima.
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                // Sem publicadores. O canal sempre guarda os últimos eventos, então
                // qualquer descarte já apareceu como lacuna e foi reposto acima.
                Err(broadcast::error::RecvError::Closed) => self.encerrada = true,
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use std::time::Duration;

    use super::*;
    use agi_protocolo::{AprovacaoId, ComandoId, Decisao};

    #[tokio::test]
    async fn ultima_assinatura_libera_o_diario() {
        let p = Publicador::new(Diario::em_memoria().expect("diário"));
        let diario = Arc::downgrade(p.diario());
        let assinatura = p.assinar(Sequencia(0)).await.expect("assina");
        drop(p);
        assert!(diario.upgrade().is_some());
        drop(assinatura);
        assert!(diario.upgrade().is_none());
    }

    fn t1() -> ThreadId {
        ThreadId("t1".into())
    }

    fn texto(t: &str) -> CorpoEvento {
        CorpoEvento::TextoParcial { texto: t.into() }
    }

    #[tokio::test]
    async fn replay_nao_bloqueia_a_thread_do_executor() {
        let publicador = Publicador::new(Diario::em_memoria().expect("diário"));
        publicador.assinar(Sequencia(0)).await.expect("assina");
        let leitura = publicador
            .diario
            .lock()
            .await
            .ultima_leitura
            .get()
            .expect("leitura");
        assert_ne!(leitura, std::thread::current().id());
    }

    /// Depois do commit, o evento vai ao canal sem nova leitura do banco: uma
    /// leitura que falha não pode deixar o assinante esperando por um evento
    /// que anexar já confirmou.
    #[tokio::test]
    async fn evento_confirmado_chega_ao_assinante_mesmo_se_a_leitura_falha() {
        let publicador = Publicador::new(Diario::em_memoria().expect("diário em memória"));
        let mut assinatura = publicador.assinar(Sequencia(0)).await.expect("assina");
        publicador.diario.lock().await.falhar_leitura = true;

        let seq = publicador.anexar(t1(), texto("confirmado")).await;

        assert_eq!(seq.expect("anexa"), Sequencia(1));
        let ev = tokio::time::timeout(Duration::from_secs(2), assinatura.proximo())
            .await
            .expect("o evento confirmado tem que chegar")
            .expect("replay");
        assert_eq!(
            ev.map(|e| (e.seq, e.corpo)),
            Some((Sequencia(1), texto("confirmado")))
        );
    }

    /// Força a janela: enquanto a assinatura está entre copiar o histórico e
    /// se inscrever, outra tarefa tenta publicar. Com o lock seguro nas duas
    /// etapas, a publicação espera e chega pelo canal; se o lock fosse solto
    /// no meio, o evento não estaria nem no histórico nem no canal.
    #[tokio::test]
    async fn evento_publicado_na_janela_entre_historico_e_inscricao_nao_se_perde() {
        let publicador = Publicador::new(Diario::em_memoria().expect("diário em memória"));
        publicador
            .anexar(t1(), texto("antes"))
            .await
            .expect("anexa");
        let outro = publicador.clone();
        let publicacao = tokio::spawn(async move { outro.anexar(t1(), texto("na janela")).await });

        let mut assinatura = publicador
            .assinar_com_intervalo(Sequencia(0), async {
                for _ in 0..20 {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .expect("assina");
        publicacao.await.expect("tarefa").expect("anexa");

        let mut proximo = async || {
            tokio::time::timeout(Duration::from_secs(2), assinatura.proximo())
                .await
                .expect("o evento da janela não pode se perder")
                .expect("replay")
        };
        assert_eq!(
            proximo().await.map(|e| (e.seq, e.corpo)),
            Some((Sequencia(1), texto("antes")))
        );
        assert_eq!(
            proximo().await.map(|e| (e.seq, e.corpo)),
            Some((Sequencia(2), texto("na janela")))
        );
    }

    #[tokio::test]
    async fn ja_decidida_reconhece_decisao_e_nao_confunde_ids() {
        let publicador = Publicador::new(Diario::em_memoria().expect("diário em memória"));
        let id = AprovacaoId("a1".into());
        publicador
            .anexar(
                t1(),
                CorpoEvento::AprovacaoPendente {
                    aprovacao: id.clone(),
                    ferramenta: "Write".into(),
                    entrada: serde_json::Value::Null,
                },
            )
            .await
            .expect("registra aprovação pendente");
        assert!(!publicador.ja_decidida(&id).await);
        assert!(!publicador.ja_decidida(&AprovacaoId("outra".into())).await);

        publicador
            .decidir(ComandoId("c1".into()), &id, Decisao::Aprovar)
            .await
            .expect("decide");

        assert!(publicador.ja_decidida(&id).await);
        assert!(!publicador.ja_decidida(&AprovacaoId("outra".into())).await);
    }
}
