//! El estado que el agente le manda al server: solo lo que la web necesita.
//!
//! Privacidad: nada de nombres de invocador, historial ni chat. Son el cliente (abierto o
//! cerrado), la fase y, según la fase, el ready check o el tiempo en cola o la champ
//! select, y el lobby con lo que se puede elegir para armar la partida (los Riot ID de los
//! amigos conectados salen solo cuando el dueño de la PC los pide).

use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::champ_select::ChampSelectState;
use crate::game_phase::GamePhase;
use crate::lobby::Lobby;
use crate::lobby_options::LobbyOptions;
use crate::ready_check::ReadyCheck;

/// Si el cliente de LoL está abierto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClientState {
    /// El cliente está abierto y el agente conectado a él.
    Open,
    /// El cliente está cerrado (o todavía no se pudo conectar).
    Closed,
}

/// El estado del cliente de LoL que ve la web. Es el cuerpo del mensaje `state` del canal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameState {
    /// Si el cliente está abierto.
    pub client_state: ClientState,
    /// La fase con el nombre del LCU (`None` es una fase; `null` es "cliente cerrado").
    #[serde(
        serialize_with = "serialize_phase",
        deserialize_with = "deserialize_phase"
    )]
    pub phase: Option<GamePhase>,
    /// El ready check en curso: solo en `ReadyCheck` (puede faltar un instante al saltar).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ready_check: Option<ReadyCheck>,
    /// Segundos en cola cuando se leyó: solo en `Matchmaking` (la web sigue la cuenta).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_seconds: Option<u32>,
    /// La champ select, con las skins del jugador: solo en `ChampSelect` (puede faltar un
    /// instante al empezar).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub champ_select: Option<ChampSelectState>,
    /// El lobby actual: solo en `Lobby` y `Matchmaking`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lobby: Option<Arc<Lobby>>,
    /// Colas y amigos invitables: solo después de que el celular los pidió, en `None`,
    /// `Lobby` y `Matchmaking`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lobby_options: Option<Arc<LobbyOptions>>,
}

impl GameState {
    /// Cliente cerrado: no hay fase.
    pub const CLOSED: Self = Self {
        client_state: ClientState::Closed,
        phase: None,
        ready_check: None,
        queue_seconds: None,
        champ_select: None,
        lobby: None,
        lobby_options: None,
    };

    /// Cliente abierto en esta fase.
    #[must_use]
    pub const fn open_in(phase: GamePhase) -> Self {
        Self {
            client_state: ClientState::Open,
            phase: Some(phase),
            ready_check: None,
            queue_seconds: None,
            champ_select: None,
            lobby: None,
            lobby_options: None,
        }
    }
}

#[expect(
    clippy::ref_option,
    clippy::trivially_copy_pass_by_ref,
    reason = "la firma de `serialize_with` la impone serde"
)]
fn serialize_phase<S: Serializer>(
    phase: &Option<GamePhase>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match phase {
        Some(phase) => serializer.serialize_some(phase.as_lcu_str()),
        None => serializer.serialize_none(),
    }
}

fn deserialize_phase<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<GamePhase>, D::Error> {
    let raw = Option::<String>::deserialize(deserializer)?;
    Ok(raw.as_deref().map(GamePhase::parse))
}

#[cfg(test)]
mod tests {
    use super::{ClientState, GameState};
    use crate::game_phase::GamePhase;
    use crate::ready_check::{PlayerResponse, ReadyCheck};

    #[test]
    fn el_cliente_cerrado_se_escribe_con_fase_null() {
        let json = serde_json::to_string(&GameState::CLOSED).unwrap();

        assert_eq!(json, r#"{"clientState":"closed","phase":null}"#);
    }

    #[test]
    fn la_fase_se_escribe_con_el_nombre_del_lcu() {
        let json = serde_json::to_string(&GameState::open_in(GamePhase::Idle)).unwrap();

        assert_eq!(json, r#"{"clientState":"open","phase":"None"}"#);
    }

    #[test]
    fn una_fase_desconocida_vuelve_como_unknown() {
        let state: GameState =
            serde_json::from_str(r#"{"clientState":"open","phase":"Arena2027"}"#).unwrap();

        assert_eq!(state.client_state, ClientState::Open);
        assert_eq!(state.phase, Some(GamePhase::Unknown));
    }

    #[test]
    fn el_ready_check_va_con_los_nombres_del_contrato() {
        let state = GameState {
            ready_check: Some(ReadyCheck {
                player_response: PlayerResponse::Pending,
                seconds_left: 9,
            }),
            ..GameState::open_in(GamePhase::ReadyCheck)
        };

        assert_eq!(
            serde_json::to_string(&state).unwrap(),
            r#"{"clientState":"open","phase":"ReadyCheck","readyCheck":{"playerResponse":"None","secondsLeft":9}}"#
        );
    }

    #[test]
    fn el_tiempo_en_cola_va_solo_si_se_conoce() {
        let state = GameState {
            queue_seconds: Some(151),
            ..GameState::open_in(GamePhase::Matchmaking)
        };

        assert_eq!(
            serde_json::to_string(&state).unwrap(),
            r#"{"clientState":"open","phase":"Matchmaking","queueSeconds":151}"#
        );
    }
}
