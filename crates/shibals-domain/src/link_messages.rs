//! Los mensajes del canal en vivo con el server.
//!
//! Es la copia en Rust del contrato de
//! `shibals-server/src/adapters/dtos/ws/agent-messages.contracts.ts`; los ejemplos JSON de
//! `tests/contracts/` son idénticos a los del server y un test los lee y los vuelve a escribir
//! igual.
//!
//! Tope de 64 kB por mensaje en las dos puntas. Lo que no se entiende se descarta (puede venir
//! de un server más nuevo): el que llama registra solo el motivo, nunca el contenido.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::game_state::GameState;

/// Tope de cada mensaje, en bytes: 64 kB.
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;

/// Por qué un mensaje no se pudo leer o escribir.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum MessageError {
    /// Supera [`MAX_MESSAGE_BYTES`].
    #[error("el mensaje supera los 64 kB")]
    TooLarge,
    /// No es un JSON con la forma de un mensaje conocido.
    #[error("el mensaje no se entiende")]
    Malformed,
}

/// agente → server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
#[expect(
    clippy::large_enum_variant,
    reason = "el estado lleva la champ select (~1 kB, listas acotadas) en el stack: sin asignar"
)]
pub enum AgentMessage {
    /// Saludo al conectar.
    Hello {
        /// Versión del agente (por ejemplo `0.1.0`).
        agent_version: String,
    },
    /// El estado cambió (se manda al instante; las ráfagas de 50 ms, juntas).
    State(GameState),
    /// Respuesta a un comando.
    CommandResult {
        /// El `commandId` del comando.
        command_id: String,
        /// Si se hizo.
        ok: bool,
        /// Por qué no (kebab-case); solo si `ok` es `false`.
        #[serde(skip_serializing_if = "Option::is_none")]
        error_code: Option<String>,
    },
}

impl AgentMessage {
    /// Escribe el mensaje como JSON de una línea.
    ///
    /// # Errors
    ///
    /// [`MessageError::TooLarge`] si pasa de 64 kB; [`MessageError::Malformed`] si `serde` no
    /// pudo escribirlo (no pasa con estos tipos).
    pub fn to_json(&self) -> Result<String, MessageError> {
        let json = serde_json::to_string(self).map_err(|_| MessageError::Malformed)?;
        if json.len() > MAX_MESSAGE_BYTES {
            return Err(MessageError::TooLarge);
        }
        Ok(json)
    }
}

/// server → agente.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum ServerMessage {
    /// Un comando para ejecutar. El agente lo valida con [`crate::agent_command::AgentCommand`]
    /// antes de hacer nada: acá viaja sin interpretar.
    Command {
        /// Identificador para casar la respuesta.
        command_id: String,
        /// El comando, sin validar.
        command: Value,
    },
    /// La configuración de la cuenta: llega al conectar y cada vez que cambia. El
    /// agente arranca con todo apagado hasta recibirla.
    Settings {
        /// Si el agente acepta solo la partida encontrada, a los 2 s de que salte.
        auto_accept: bool,
    },
}

impl ServerMessage {
    /// Lee un mensaje del server. Nunca entra en pánico, sean cuales sean los bytes.
    ///
    /// # Errors
    ///
    /// [`MessageError::TooLarge`] si pasa de 64 kB, o [`MessageError::Malformed`] si no es un
    /// mensaje conocido.
    pub fn parse(raw: &[u8]) -> Result<Self, MessageError> {
        if raw.len() > MAX_MESSAGE_BYTES {
            return Err(MessageError::TooLarge);
        }
        serde_json::from_slice(raw).map_err(|_| MessageError::Malformed)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{AgentMessage, MAX_MESSAGE_BYTES, MessageError, ServerMessage};
    use crate::game_phase::GamePhase;
    use crate::game_state::GameState;

    #[test]
    fn el_hello_lleva_la_version_en_camel_case() {
        let message = AgentMessage::Hello {
            agent_version: "0.1.0".to_owned(),
        };

        assert_eq!(
            message.to_json().unwrap(),
            r#"{"type":"hello","agentVersion":"0.1.0"}"#
        );
    }

    #[test]
    fn el_state_lleva_el_tipo_y_el_estado_en_el_mismo_objeto() {
        let message = AgentMessage::State(GameState::open_in(GamePhase::Lobby));

        assert_eq!(
            message.to_json().unwrap(),
            r#"{"type":"state","clientState":"open","phase":"Lobby"}"#
        );
    }

    #[test]
    fn el_resultado_ok_no_lleva_error_code() {
        let message = AgentMessage::CommandResult {
            command_id: "abc".to_owned(),
            ok: true,
            error_code: None,
        };

        assert_eq!(
            message.to_json().unwrap(),
            r#"{"type":"command-result","commandId":"abc","ok":true}"#
        );
    }

    #[test]
    fn lee_un_comando_sin_interpretarlo() {
        let raw = br#"{"type":"command","commandId":"c1","command":{"type":"ping"}}"#;

        let ServerMessage::Command {
            command_id,
            command,
        } = ServerMessage::parse(raw).unwrap()
        else {
            panic!("no es un comando");
        };

        assert_eq!(command_id, "c1");
        assert_eq!(command["type"], "ping");
    }

    #[test]
    fn lee_la_configuracion_de_la_cuenta() {
        let raw = br#"{"type":"settings","autoAccept":true}"#;

        assert_eq!(
            ServerMessage::parse(raw),
            Ok(ServerMessage::Settings { auto_accept: true })
        );
    }

    #[test]
    fn un_mensaje_de_un_tipo_que_no_conoce_es_malformado() {
        let raw = br#"{"type":"lobby-invite","from":"x"}"#;

        assert_eq!(ServerMessage::parse(raw), Err(MessageError::Malformed));
    }

    #[test]
    fn un_mensaje_de_mas_de_64_kb_se_rechaza_sin_leerlo() {
        let raw = vec![b' '; MAX_MESSAGE_BYTES + 1];

        assert_eq!(ServerMessage::parse(&raw), Err(MessageError::TooLarge));
    }

    #[test]
    fn un_mensaje_que_escribe_el_agente_no_pasa_de_64_kb() {
        let message = AgentMessage::CommandResult {
            command_id: "x".repeat(MAX_MESSAGE_BYTES),
            ok: true,
            error_code: None,
        };

        assert_eq!(message.to_json(), Err(MessageError::TooLarge));
    }

    proptest! {
        #[test]
        fn ningun_mensaje_del_server_hace_entrar_en_panico_al_parser(
            raw in proptest::collection::vec(any::<u8>(), 0..2048)
        ) {
            let _ = ServerMessage::parse(&raw);
        }

        #[test]
        fn un_mensaje_enorme_siempre_es_too_large(extra in 1usize..4096) {
            let raw = vec![b'{'; MAX_MESSAGE_BYTES.saturating_add(extra)];

            prop_assert_eq!(ServerMessage::parse(&raw), Err(MessageError::TooLarge));
        }
    }
}
