//! Cuándo el agente busca e instala una actualización. Puro: lo usa
//! `app/src/updater.rs`, que es el que habla con el server y con el plugin de Tauri.
//!
//! - **Buscar:** al arrancar (con la PC vinculada y conectada) y cada [`CHECK_EVERY`], **nunca
//!   en modo dormido** (durante la partida el agente no hace nada).
//! - **Instalar** (que cierra el agente y lo vuelve a abrir): solo con el cliente de LoL cerrado o
//!   en las fases `None` y `Lobby`. Nunca en la cola, el ready check, la champ select ni la
//!   partida.

use std::time::Duration;

use shibals_domain::game_phase::{AgentMode, GamePhase};

use crate::watch_client::AgentStatus;

/// Cada cuánto se busca una versión nueva. Es el único timer que suma el updater; si vence en
/// modo dormido, no se busca hasta que termine la partida.
pub const CHECK_EVERY: Duration = Duration::from_hours(6);

/// Si se puede preguntar al server por una versión nueva en este modo.
#[must_use]
pub const fn may_check(mode: AgentMode) -> bool {
    !matches!(mode, AgentMode::Asleep)
}

/// Si se puede instalar ahora: el cliente cerrado, o abierto sin lobby o en el lobby.
#[must_use]
pub const fn may_install(status: &AgentStatus) -> bool {
    match status.mode {
        AgentMode::Waiting => true,
        AgentMode::Asleep => false,
        AgentMode::Attentive => matches!(status.phase, Some(GamePhase::Idle | GamePhase::Lobby)),
    }
}

#[cfg(test)]
mod tests {
    use shibals_domain::game_phase::{AgentMode, GamePhase};

    use super::{may_check, may_install};
    use crate::watch_client::AgentStatus;

    fn attentive(phase: GamePhase) -> AgentStatus {
        AgentStatus {
            mode: AgentMode::Attentive,
            phase: Some(phase),
            ..AgentStatus::WAITING
        }
    }

    fn asleep(phase: GamePhase) -> AgentStatus {
        AgentStatus {
            mode: AgentMode::Asleep,
            phase: Some(phase),
            ..AgentStatus::WAITING
        }
    }

    #[test]
    fn no_busca_en_modo_dormido() {
        assert!(!may_check(AgentMode::Asleep));
    }

    #[test]
    fn busca_con_el_cliente_cerrado_o_atento() {
        assert!(may_check(AgentMode::Waiting));
        assert!(may_check(AgentMode::Attentive));
    }

    #[test]
    fn instala_con_el_cliente_cerrado() {
        assert!(may_install(&AgentStatus::WAITING));
    }

    #[test]
    fn instala_sin_lobby_o_en_el_lobby() {
        assert!(may_install(&attentive(GamePhase::Idle)));
        assert!(may_install(&attentive(GamePhase::Lobby)));
    }

    #[test]
    fn no_instala_en_la_champ_select_ni_en_la_partida() {
        for status in [
            attentive(GamePhase::ChampSelect),
            asleep(GamePhase::GameStart),
            asleep(GamePhase::InProgress),
            asleep(GamePhase::Reconnect),
        ] {
            assert!(!may_install(&status), "{status:?}");
        }
    }

    #[test]
    fn no_instala_en_la_cola_ni_en_el_ready_check() {
        for phase in [
            GamePhase::Matchmaking,
            GamePhase::ReadyCheck,
            GamePhase::CheckedIntoTournament,
            GamePhase::EndOfGame,
            GamePhase::Unknown,
        ] {
            assert!(!may_install(&attentive(phase)), "{phase:?}");
        }
    }

    #[test]
    fn atento_sin_fase_leida_todavia_no_instala() {
        let status = AgentStatus {
            mode: AgentMode::Attentive,
            ..AgentStatus::WAITING
        };

        assert!(!may_install(&status));
    }
}
