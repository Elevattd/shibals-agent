//! El estado del agente como fuente de cambios para el canal con el server.

use shibals_core::ports::StatusFeed;
use shibals_core::watch_client::AgentStatus;
use tokio::sync::watch;

/// Adapta el canal `watch` del agente al puerto [`StatusFeed`]. `watch` se queda con el último
/// valor: si hay varios cambios seguidos, el canal los junta y el último gana (justo lo que
/// hace falta para reportar el estado).
pub struct WatchFeed(watch::Receiver<AgentStatus>);

impl WatchFeed {
    /// Escucha los cambios de este canal.
    pub const fn new(receiver: watch::Receiver<AgentStatus>) -> Self {
        Self(receiver)
    }
}

impl StatusFeed for WatchFeed {
    fn current(&self) -> AgentStatus {
        self.0.borrow().clone()
    }

    async fn changed(&mut self) -> Option<AgentStatus> {
        self.0.changed().await.ok()?;
        Some(self.0.borrow_and_update().clone())
    }
}

#[cfg(test)]
mod tests {
    use shibals_core::ports::StatusFeed;
    use shibals_core::watch_client::AgentStatus;
    use shibals_domain::game_phase::{AgentMode, GamePhase};
    use tokio::sync::watch;

    use super::WatchFeed;

    const LOBBY: AgentStatus = AgentStatus {
        mode: AgentMode::Attentive,
        phase: Some(GamePhase::Lobby),
        ..AgentStatus::WAITING
    };

    #[tokio::test]
    async fn entrega_cada_cambio_y_conoce_el_estado_actual() {
        let (sender, receiver) = watch::channel(AgentStatus::WAITING);
        let mut feed = WatchFeed::new(receiver);
        assert_eq!(feed.current(), AgentStatus::WAITING);

        sender.send_replace(LOBBY);

        assert_eq!(feed.changed().await, Some(LOBBY));
        assert_eq!(feed.current(), LOBBY);
    }

    #[tokio::test]
    async fn varios_cambios_seguidos_se_juntan_en_el_ultimo() {
        let (sender, receiver) = watch::channel(AgentStatus::WAITING);
        let mut feed = WatchFeed::new(receiver);
        sender.send_replace(LOBBY);
        sender.send_replace(AgentStatus::WAITING);

        assert_eq!(feed.changed().await, Some(AgentStatus::WAITING));
    }

    #[tokio::test]
    async fn si_el_agente_termina_no_hay_mas_cambios() {
        let (sender, receiver) = watch::channel(AgentStatus::WAITING);
        let mut feed = WatchFeed::new(receiver);
        drop(sender);

        assert_eq!(feed.changed().await, None);
    }
}
