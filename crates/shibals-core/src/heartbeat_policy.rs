//! Cada cuánto manda el agente un ping de WebSocket al server.

use std::time::Duration;

use shibals_domain::game_phase::AgentMode;

/// Latido con el cliente abierto o cerrado.
pub const AWAKE_INTERVAL: Duration = Duration::from_secs(30);

/// Latido en modo dormido (partida): es el único timer del agente mientras se juega.
pub const ASLEEP_INTERVAL: Duration = Duration::from_secs(60);

/// El intervalo entre pings que le toca a este modo. El server da por caído al agente a los
/// 150 s sin señales, así que los dos dejan margen.
#[must_use]
pub const fn heartbeat_interval(mode: AgentMode) -> Duration {
    match mode {
        AgentMode::Asleep => ASLEEP_INTERVAL,
        AgentMode::Waiting | AgentMode::Attentive => AWAKE_INTERVAL,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use shibals_domain::game_phase::AgentMode;

    use super::{ASLEEP_INTERVAL, heartbeat_interval};

    #[test]
    fn en_modo_dormido_el_latido_es_cada_60_segundos() {
        assert_eq!(
            heartbeat_interval(AgentMode::Asleep),
            Duration::from_secs(60)
        );
    }

    #[test]
    fn fuera_de_partida_el_latido_es_cada_30_segundos() {
        for mode in [AgentMode::Waiting, AgentMode::Attentive] {
            assert_eq!(heartbeat_interval(mode), Duration::from_secs(30));
        }
    }

    #[test]
    fn el_latido_dormido_deja_margen_antes_de_los_150_segundos_del_server() {
        assert!(ASLEEP_INTERVAL.saturating_mul(2) < Duration::from_secs(150));
    }
}
