//! Fases del flujo de juego del cliente y el modo del agente que corresponde a cada una.

/// Fase del cliente según `GET /lol-gameflow/v1/gameflow-phase` y su evento.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GamePhase {
    /// `None`: el cliente está abierto, sin lobby.
    Idle,
    /// `Lobby`: armando el grupo.
    Lobby,
    /// `Matchmaking`: buscando partida.
    Matchmaking,
    /// `CheckedIntoTournament`: anotado en Clash.
    CheckedIntoTournament,
    /// `ReadyCheck`: partida encontrada, esperando aceptar.
    ReadyCheck,
    /// `ChampSelect`: selección de campeones.
    ChampSelect,
    /// `GameStart`: arrancando el juego.
    GameStart,
    /// `FailedToLaunch`: el juego no pudo arrancar.
    FailedToLaunch,
    /// `InProgress`: jugando.
    InProgress,
    /// `Reconnect`: el juego se cerró y se puede reconectar.
    Reconnect,
    /// `WaitingForStats`: terminó la partida, esperando las estadísticas.
    WaitingForStats,
    /// `PreEndOfGame`: pantalla previa al fin de partida (honores).
    PreEndOfGame,
    /// `EndOfGame`: pantalla de fin de partida.
    EndOfGame,
    /// `TerminatedInError`: la partida terminó con error.
    TerminatedInError,
    /// Cualquier otra: un parche de Riot sumó una fase. No rompe nada, se trata como fuera de
    /// partida.
    Unknown,
}

/// En qué modo tiene que estar el agente ("Ciclo de vida y consumo").
///
/// "Despertando" no es un modo: es la transición de `Asleep` a `Attentive`, en la que el agente
/// se vuelve a suscribir y lee la fase una vez.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentMode {
    /// Cliente cerrado: solo un vigilante del sistema de archivos, cero polling.
    Waiting,
    /// Cliente abierto fuera de partida: suscripto a fase, ready check y champ select.
    Attentive,
    /// En partida: suscripto solo a la fase, sin hacer nada hasta que cambie.
    Asleep,
}

impl GamePhase {
    /// Interpreta el texto que manda el LCU. Una fase desconocida es `Unknown`, nunca un error.
    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw {
            "None" => Self::Idle,
            "Lobby" => Self::Lobby,
            "Matchmaking" => Self::Matchmaking,
            "CheckedIntoTournament" => Self::CheckedIntoTournament,
            "ReadyCheck" => Self::ReadyCheck,
            "ChampSelect" => Self::ChampSelect,
            "GameStart" => Self::GameStart,
            "FailedToLaunch" => Self::FailedToLaunch,
            "InProgress" => Self::InProgress,
            "Reconnect" => Self::Reconnect,
            "WaitingForStats" => Self::WaitingForStats,
            "PreEndOfGame" => Self::PreEndOfGame,
            "EndOfGame" => Self::EndOfGame,
            "TerminatedInError" => Self::TerminatedInError,
            _ => Self::Unknown,
        }
    }

    /// El nombre de la fase tal como lo manda el LCU (`Unknown` no tiene uno propio).
    #[must_use]
    pub const fn as_lcu_str(self) -> &'static str {
        match self {
            Self::Idle => "None",
            Self::Lobby => "Lobby",
            Self::Matchmaking => "Matchmaking",
            Self::CheckedIntoTournament => "CheckedIntoTournament",
            Self::ReadyCheck => "ReadyCheck",
            Self::ChampSelect => "ChampSelect",
            Self::GameStart => "GameStart",
            Self::FailedToLaunch => "FailedToLaunch",
            Self::InProgress => "InProgress",
            Self::Reconnect => "Reconnect",
            Self::WaitingForStats => "WaitingForStats",
            Self::PreEndOfGame => "PreEndOfGame",
            Self::EndOfGame => "EndOfGame",
            Self::TerminatedInError => "TerminatedInError",
            Self::Unknown => "Unknown",
        }
    }

    /// Si la fase es "dentro de la partida": ahí el agente duerme y no toca nada.
    #[must_use]
    pub const fn is_in_game(self) -> bool {
        matches!(self, Self::GameStart | Self::InProgress | Self::Reconnect)
    }

    /// El modo que le toca al agente con el cliente abierto en esta fase.
    #[must_use]
    pub const fn agent_mode(self) -> AgentMode {
        if self.is_in_game() {
            return AgentMode::Asleep;
        }
        AgentMode::Attentive
    }
}

#[cfg(test)]
mod tests {
    use super::{AgentMode, GamePhase};

    const KNOWN: [GamePhase; 14] = [
        GamePhase::Idle,
        GamePhase::Lobby,
        GamePhase::Matchmaking,
        GamePhase::CheckedIntoTournament,
        GamePhase::ReadyCheck,
        GamePhase::ChampSelect,
        GamePhase::GameStart,
        GamePhase::FailedToLaunch,
        GamePhase::InProgress,
        GamePhase::Reconnect,
        GamePhase::WaitingForStats,
        GamePhase::PreEndOfGame,
        GamePhase::EndOfGame,
        GamePhase::TerminatedInError,
    ];

    #[test]
    fn reconoce_cada_fase_conocida_por_su_nombre_del_lcu() {
        for phase in KNOWN {
            assert_eq!(GamePhase::parse(phase.as_lcu_str()), phase);
        }
    }

    #[test]
    fn el_none_del_lcu_es_idle() {
        assert_eq!(GamePhase::parse("None"), GamePhase::Idle);
    }

    #[test]
    fn una_fase_nueva_de_un_parche_es_unknown_y_no_rompe() {
        assert_eq!(GamePhase::parse("Arena2027"), GamePhase::Unknown);
        assert_eq!(GamePhase::parse(""), GamePhase::Unknown);
    }

    #[test]
    fn duerme_en_game_start_in_progress_y_reconnect() {
        for phase in [
            GamePhase::GameStart,
            GamePhase::InProgress,
            GamePhase::Reconnect,
        ] {
            assert_eq!(phase.agent_mode(), AgentMode::Asleep);
        }
    }

    #[test]
    fn esta_atento_en_las_demas_fases() {
        let awake = KNOWN.into_iter().filter(|phase| !phase.is_in_game());
        for phase in awake.chain([GamePhase::Unknown]) {
            assert_eq!(phase.agent_mode(), AgentMode::Attentive, "{phase:?}");
        }
    }
}
