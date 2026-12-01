//! Cambios de estado del agente preparados por el test.

use std::collections::VecDeque;
use std::future::pending;

use crate::ports::StatusFeed;
use crate::watch_client::AgentStatus;

/// Entrega los cambios que el test preparó. Al agotarse, o termina (`None`: el agente cerró) o
/// se queda esperando para siempre, según `then_closes`.
#[derive(Debug)]
pub struct FakeStatusFeed {
    /// El estado "actual".
    pub current: AgentStatus,
    /// Los cambios que van a llegar, en orden.
    pub changes: VecDeque<AgentStatus>,
    /// Si, al agotarse los cambios, el agente "cierra" (`None`).
    pub then_closes: bool,
}

impl FakeStatusFeed {
    /// Sin cambios: cierra enseguida.
    pub const fn closing(current: AgentStatus) -> Self {
        Self {
            current,
            changes: VecDeque::new(),
            then_closes: true,
        }
    }

    /// Sin cambios: se queda esperando (para probar los timers).
    pub const fn idle(current: AgentStatus) -> Self {
        Self {
            current,
            changes: VecDeque::new(),
            then_closes: false,
        }
    }
}

impl StatusFeed for FakeStatusFeed {
    fn current(&self) -> AgentStatus {
        self.current.clone()
    }

    async fn changed(&mut self) -> Option<AgentStatus> {
        if let Some(status) = self.changes.pop_front() {
            self.current = status.clone();
            return Some(status);
        }
        if self.then_closes {
            return None;
        }
        pending().await
    }
}
