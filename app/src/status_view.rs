//! El estado del agente como lo ve la ventana de diagnóstico, y el comando que lo devuelve.

use serde::Serialize;
use shibals_core::watch_client::AgentStatus;
use shibals_domain::game_phase::{AgentMode, GamePhase};
use tokio::sync::watch;

/// Evento de Tauri con cada cambio de estado (lo escucha `ui/`).
pub const STATUS_EVENT: &str = "agent-status";

/// Estado para la `ui/`: `{ "mode": "attentive", "phase": "Lobby" }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct StatusView {
    /// `waiting`, `attentive` o `asleep`.
    pub mode: &'static str,
    /// La fase con el nombre del LCU, o `null` con el cliente cerrado.
    pub phase: Option<&'static str>,
}

impl From<AgentStatus> for StatusView {
    fn from(status: AgentStatus) -> Self {
        Self {
            mode: mode_name(status.mode),
            phase: status.phase.map(GamePhase::as_lcu_str),
        }
    }
}

const fn mode_name(mode: AgentMode) -> &'static str {
    match mode {
        AgentMode::Waiting => "waiting",
        AgentMode::Attentive => "attentive",
        AgentMode::Asleep => "asleep",
    }
}

/// El último estado publicado, para quien lo pida (la ventana, al abrirse).
pub struct StatusState(pub watch::Receiver<StatusView>);

/// El último estado del agente sin traducir, para la bandeja.
pub struct AgentState(pub watch::Receiver<AgentStatus>);

/// Comando `agent_status`: el estado actual del agente.
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri entrega el `State` por valor"
)]
pub fn agent_status(state: tauri::State<'_, StatusState>) -> StatusView {
    *state.0.borrow()
}

#[cfg(test)]
mod tests {
    use shibals_core::watch_client::AgentStatus;
    use shibals_domain::game_phase::{AgentMode, GamePhase};

    use super::StatusView;

    #[test]
    fn muestra_el_modo_y_la_fase_con_el_nombre_del_lcu() {
        let status = AgentStatus {
            mode: AgentMode::Asleep,
            phase: Some(GamePhase::InProgress),
            ..AgentStatus::WAITING
        };

        assert_eq!(
            StatusView::from(status),
            StatusView {
                mode: "asleep",
                phase: Some("InProgress")
            }
        );
    }

    #[test]
    fn con_el_cliente_cerrado_no_hay_fase() {
        assert_eq!(
            StatusView::from(AgentStatus::WAITING),
            StatusView {
                mode: "waiting",
                phase: None
            }
        );
    }
}
