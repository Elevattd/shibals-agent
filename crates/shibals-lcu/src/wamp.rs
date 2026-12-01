//! WAMP 1.0 del WebSocket del LCU: suscribirse, desuscribirse y leer eventos.

use serde::Deserialize;
use serde_json::value::RawValue;
use shibals_domain::champ_select::ChampSelect;
use shibals_domain::champ_select_session::LcuSession;
use shibals_domain::game_phase::GamePhase;
use shibals_domain::lcu_event::{LcuEvent, LcuTopic};
use shibals_domain::lobby::{LcuLobby, Lobby};
use shibals_domain::ready_check::ReadyCheck;
use thiserror::Error;

/// Código WAMP para suscribirse: `[5, "<evento>"]`.
const SUBSCRIBE: u8 = 5;
/// Código WAMP para desuscribirse: `[6, "<evento>"]`.
const UNSUBSCRIBE: u8 = 6;
/// Código WAMP de un evento: `[8, "<evento>", { uri, eventType, data }]`.
const EVENT: u8 = 8;

/// Evento de la fase (`/lol-gameflow/v1/gameflow-phase`).
const GAMEFLOW_PHASE_EVENT: &str = "OnJsonApiEvent_lol-gameflow_v1_gameflow-phase";
/// Evento del ready check (`/lol-matchmaking/v1/ready-check`).
const READY_CHECK_EVENT: &str = "OnJsonApiEvent_lol-matchmaking_v1_ready-check";
/// Evento de la champ select (`/lol-champ-select/v1/session`).
const CHAMP_SELECT_EVENT: &str = "OnJsonApiEvent_lol-champ-select_v1_session";
/// Evento del lobby (`/lol-lobby/v2/lobby`).
const LOBBY_EVENT: &str = "OnJsonApiEvent_lol-lobby_v2_lobby";

/// Un mensaje que no es un evento WAMP con la forma esperada.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum WampError {
    /// No es `[código, "evento", { … }]`.
    #[error("mensaje sin la forma [código, evento, datos]")]
    Malformed,
    /// Es un evento conocido pero sus datos no tienen la forma esperada.
    #[error("datos inesperados en un evento conocido")]
    UnexpectedPayload,
}

/// `[código, "evento", { … }]`, sin copiar nada: todo se presta del texto recibido.
#[derive(Deserialize)]
struct Frame<'a>(u8, &'a str, #[serde(borrow)] Payload<'a>);

#[derive(Deserialize)]
struct Payload<'a> {
    #[serde(borrow)]
    data: &'a RawValue,
}

/// El ready check como lo manda el LCU (`/lol-matchmaking/v1/ready-check`); de lo demás que
/// trae (`declinerIds`, `dodgeWarning`, `suppressUx`) no se lee nada.
#[derive(Deserialize)]
struct RawReadyCheck<'a> {
    state: &'a str,
    #[serde(rename = "playerResponse")]
    player_response: &'a str,
    timer: f64,
}

/// Nombre del evento WAMP de cada tema.
#[must_use]
pub const fn event_name(topic: LcuTopic) -> &'static str {
    match topic {
        LcuTopic::GameflowPhase => GAMEFLOW_PHASE_EVENT,
        LcuTopic::ReadyCheck => READY_CHECK_EVENT,
        LcuTopic::ChampSelectSession => CHAMP_SELECT_EVENT,
        LcuTopic::Lobby => LOBBY_EVENT,
    }
}

/// Mensaje para suscribirse a un tema.
#[must_use]
pub fn subscribe_message(topic: LcuTopic) -> String {
    format!("[{SUBSCRIBE},\"{}\"]", event_name(topic))
}

/// Mensaje para desuscribirse de un tema.
#[must_use]
pub fn unsubscribe_message(topic: LcuTopic) -> String {
    format!("[{UNSUBSCRIBE},\"{}\"]", event_name(topic))
}

/// Interpreta un mensaje del WebSocket. `Ok(None)` si no es un evento o es uno que no interesa.
///
/// `now_epoch_ms` es la hora de la PC: con ella se lleva el tiempo de la champ select al instante
/// en que llegó el evento.
///
/// # Errors
///
/// [`WampError`] si el mensaje no tiene la forma de un evento. Nunca entra en pánico.
pub fn decode_event(frame: &str, now_epoch_ms: u64) -> Result<Option<LcuEvent>, WampError> {
    let Frame(code, name, payload) =
        serde_json::from_str(frame).map_err(|_| WampError::Malformed)?;
    if code != EVENT {
        return Ok(None);
    }
    match name {
        GAMEFLOW_PHASE_EVENT => decode_phase(payload.data).map(Some),
        READY_CHECK_EVENT => decode_ready_check(payload.data).map(Some),
        CHAMP_SELECT_EVENT => decode_champ_select(payload.data, now_epoch_ms).map(Some),
        LOBBY_EVENT => decode_lobby(payload.data).map(Some),
        _ => Ok(None),
    }
}

/// El ready check del evento. `data` es `null` cuando se borra (`eventType: "Delete"`).
fn decode_ready_check(data: &RawValue) -> Result<LcuEvent, WampError> {
    let raw: Option<RawReadyCheck<'_>> =
        serde_json::from_str(data.get()).map_err(|_| WampError::UnexpectedPayload)?;
    let ready_check =
        raw.and_then(|raw| ReadyCheck::from_lcu(raw.state, raw.player_response, raw.timer));
    Ok(LcuEvent::ReadyCheckChanged(ready_check))
}

/// La champ select del evento. `data` es `null` cuando se borra la sesión.
fn decode_champ_select(data: &RawValue, now_epoch_ms: u64) -> Result<LcuEvent, WampError> {
    let session: Option<LcuSession<'_>> =
        serde_json::from_str(data.get()).map_err(|_| WampError::UnexpectedPayload)?;
    Ok(LcuEvent::ChampSelectChanged(session.as_ref().and_then(
        |session| ChampSelect::from_session(session, now_epoch_ms),
    )))
}

/// El lobby del evento. `data` es `null` cuando se borra (el jugador salió).
fn decode_lobby(data: &RawValue) -> Result<LcuEvent, WampError> {
    let raw: Option<LcuLobby> =
        serde_json::from_str(data.get()).map_err(|_| WampError::UnexpectedPayload)?;
    Ok(LcuEvent::LobbyChanged(
        raw.as_ref().map(|raw| Box::new(Lobby::from_lcu(raw))),
    ))
}

fn decode_phase(data: &RawValue) -> Result<LcuEvent, WampError> {
    let raw: &str = serde_json::from_str(data.get()).map_err(|_| WampError::UnexpectedPayload)?;
    Ok(LcuEvent::PhaseChanged(GamePhase::parse(raw)))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use shibals_domain::game_phase::GamePhase;
    use shibals_domain::lcu_event::{LcuEvent, LcuTopic};
    use shibals_domain::ready_check::{PlayerResponse, ReadyCheck};

    use super::{WampError, decode_event, subscribe_message, unsubscribe_message};

    #[test]
    fn arma_la_suscripcion_a_la_fase() {
        assert_eq!(
            subscribe_message(LcuTopic::GameflowPhase),
            r#"[5,"OnJsonApiEvent_lol-gameflow_v1_gameflow-phase"]"#
        );
    }

    #[test]
    fn arma_la_desuscripcion_de_la_champ_select() {
        assert_eq!(
            unsubscribe_message(LcuTopic::ChampSelectSession),
            r#"[6,"OnJsonApiEvent_lol-champ-select_v1_session"]"#
        );
    }

    #[test]
    fn decodifica_un_cambio_de_fase() {
        let frame = r#"[8,"OnJsonApiEvent_lol-gameflow_v1_gameflow-phase",{"data":"InProgress","eventType":"Update","uri":"/lol-gameflow/v1/gameflow-phase"}]"#;

        assert_eq!(
            decode_event(frame, 0),
            Ok(Some(LcuEvent::PhaseChanged(GamePhase::InProgress)))
        );
    }

    #[test]
    fn decodifica_el_ready_check_con_la_respuesta_y_los_segundos_que_quedan() {
        let frame = r#"[8,"OnJsonApiEvent_lol-matchmaking_v1_ready-check",{"data":{"declinerIds":[],"dodgeWarning":"None","playerResponse":"None","state":"InProgress","suppressUx":false,"timer":2.5},"eventType":"Update","uri":"/lol-matchmaking/v1/ready-check"}]"#;

        assert_eq!(
            decode_event(frame, 0),
            Ok(Some(LcuEvent::ReadyCheckChanged(Some(ReadyCheck {
                player_response: PlayerResponse::Pending,
                seconds_left: 8,
            }))))
        );
    }

    #[test]
    fn un_ready_check_borrado_o_terminado_es_ninguno() {
        let deleted = r#"[8,"OnJsonApiEvent_lol-matchmaking_v1_ready-check",{"data":null,"eventType":"Delete","uri":"/lol-matchmaking/v1/ready-check"}]"#;
        let finished = r#"[8,"OnJsonApiEvent_lol-matchmaking_v1_ready-check",{"data":{"playerResponse":"Accepted","state":"EveryoneReady","timer":6.0},"eventType":"Update","uri":"/x"}]"#;

        assert_eq!(
            decode_event(deleted, 0),
            Ok(Some(LcuEvent::ReadyCheckChanged(None)))
        );
        assert_eq!(
            decode_event(finished, 0),
            Ok(Some(LcuEvent::ReadyCheckChanged(None)))
        );
    }

    #[test]
    fn un_ready_check_sin_los_campos_esperados_es_un_error_de_datos() {
        let frame = r#"[8,"OnJsonApiEvent_lol-matchmaking_v1_ready-check",{"data":{"state":"InProgress"}}]"#;

        assert_eq!(decode_event(frame, 0), Err(WampError::UnexpectedPayload));
    }

    #[test]
    fn ignora_eventos_que_no_interesan_y_mensajes_que_no_son_eventos() {
        let other =
            r#"[8,"OnJsonApiEvent_lol-chat_v1_me",{"data":{},"eventType":"Update","uri":"/x"}]"#;
        let not_event = r#"[5,"OnJsonApiEvent_lol-gameflow_v1_gameflow-phase",{"data":null}]"#;

        assert_eq!(decode_event(other, 0), Ok(None));
        assert_eq!(decode_event(not_event, 0), Ok(None));
    }

    #[test]
    fn decodifica_el_lobby_y_su_borrado() {
        let changed = r#"[8,"OnJsonApiEvent_lol-lobby_v2_lobby",{"uri":"/lol-lobby/v2/lobby","eventType":"Update","data":{"canStartActivity":true,"gameConfig":{"queueId":450,"mapId":12},"localMember":{"summonerId":1,"isLeader":true},"members":[{"summonerId":1,"gameName":"Yo","gameTag":"LAS","isLeader":true}],"invitations":[]}}]"#;
        let deleted = r#"[8,"OnJsonApiEvent_lol-lobby_v2_lobby",{"uri":"/lol-lobby/v2/lobby","eventType":"Delete","data":null}]"#;

        let Ok(Some(LcuEvent::LobbyChanged(Some(lobby)))) = decode_event(changed, 0) else {
            panic!("no es un lobby");
        };

        assert!(lobby.is_leader && lobby.can_search);
        assert_eq!(lobby.me().unwrap().name.as_str(), "Yo#LAS");
        assert_eq!(
            decode_event(deleted, 0),
            Ok(Some(LcuEvent::LobbyChanged(None)))
        );
        assert_eq!(
            subscribe_message(LcuTopic::Lobby),
            r#"[5,"OnJsonApiEvent_lol-lobby_v2_lobby"]"#
        );
    }

    #[test]
    fn una_fase_que_no_es_texto_es_un_error_de_datos() {
        let frame = r#"[8,"OnJsonApiEvent_lol-gameflow_v1_gameflow-phase",{"data":42}]"#;

        assert_eq!(decode_event(frame, 0), Err(WampError::UnexpectedPayload));
    }

    #[test]
    fn rechaza_lo_que_no_es_un_evento_wamp() {
        for frame in ["", "hola", "[]", "[8]", r#"[0,"sesion",1,"server"]"#, "{}"] {
            assert_eq!(decode_event(frame, 0), Err(WampError::Malformed), "{frame}");
        }
    }

    #[test]
    fn decodifica_la_champ_select_de_una_sesion() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../shibals-domain/tests/fixtures/champ-select/picks-my-turn.json");
        let data = std::fs::read_to_string(path).unwrap();
        let frame = format!(
            r#"[8,"OnJsonApiEvent_lol-champ-select_v1_session",{{"data":{data},"eventType":"Update","uri":"/lol-champ-select/v1/session"}}]"#
        );

        let Ok(Some(LcuEvent::ChampSelectChanged(Some(champ_select)))) = decode_event(&frame, 0)
        else {
            panic!("no se decodificó la champ select");
        };

        assert_eq!(champ_select.my_cell_id, 2);
        assert!(champ_select.my_action.is_some());
    }

    #[test]
    fn una_champ_select_borrada_es_ninguna() {
        let frame = r#"[8,"OnJsonApiEvent_lol-champ-select_v1_session",{"data":null,"eventType":"Delete","uri":"/lol-champ-select/v1/session"}]"#;

        assert_eq!(
            decode_event(frame, 0),
            Ok(Some(LcuEvent::ChampSelectChanged(None)))
        );
    }

    proptest! {
        #[test]
        fn ninguna_champ_select_con_datos_al_azar_lo_hace_entrar_en_panico(data in "\\PC{0,300}") {
            let frame = format!(
                r#"[8,"OnJsonApiEvent_lol-champ-select_v1_session",{{"data":{data}}}]"#
            );
            let _ = decode_event(&frame, 0);
        }

        #[test]
        fn ningun_texto_al_azar_lo_hace_entrar_en_panico(frame in "\\PC{0,400}") {
            let _ = decode_event(&frame, 0);
        }

        #[test]
        fn ningun_ready_check_con_datos_al_azar_lo_hace_entrar_en_panico(data in "\\PC{0,200}") {
            let frame = format!(
                r#"[8,"OnJsonApiEvent_lol-matchmaking_v1_ready-check",{{"data":{data}}}]"#
            );
            let _ = decode_event(&frame, 0);
        }

        #[test]
        fn ningun_evento_con_datos_al_azar_lo_hace_entrar_en_panico(data in "\\PC{0,200}") {
            let frame = format!(
                r#"[8,"OnJsonApiEvent_lol-gameflow_v1_gameflow-phase",{{"data":{data}}}]"#
            );
            let _ = decode_event(&frame, 0);
        }
    }
}
