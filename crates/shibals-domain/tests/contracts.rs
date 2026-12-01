//! Contrato con el server: cada ejemplo JSON de `tests/contracts/` (copia idéntica de
//! `shibals-server/test/contracts/agent-messages/`) se lee y se vuelve a escribir igual.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::fs;
use std::path::PathBuf;

use serde::Serialize;
use serde::de::DeserializeOwned;
use shibals_domain::agent_command::AgentCommand;
use shibals_domain::link_messages::{AgentMessage, ServerMessage};

/// Los ejemplos de mensajes del server → agente.
const SERVER_MESSAGES: [&str; 18] = [
    "command-ping",
    "command-accept-ready-check",
    "command-decline-ready-check",
    "command-hover-champion",
    "command-lock-champion",
    "command-set-summoner-spells",
    "command-set-rune-page",
    "command-select-skin",
    "command-apply-recommended-runes",
    "command-load-lobby-options",
    "command-create-lobby",
    "command-create-custom-lobby",
    "command-set-positions",
    "command-invite-friends",
    "command-start-matchmaking",
    "command-stop-matchmaking",
    "command-leave-lobby",
    "settings",
];

fn example(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/contracts")
        .join(format!("{name}.json"));
    fs::read_to_string(path).unwrap().replace("\r\n", "\n")
}

/// El mismo formato que escribe el server: JSON de 2 espacios y salto de línea final.
fn round_trip<T: DeserializeOwned + Serialize>(name: &str) {
    let original = example(name);
    let message: T = serde_json::from_str(&original).unwrap();
    let rewritten = format!("{}\n", serde_json::to_string_pretty(&message).unwrap());

    assert_eq!(rewritten, original, "{name}.json");
}

#[test]
fn los_mensajes_del_agente_se_vuelven_a_escribir_igual() {
    for name in [
        "hello",
        "state-client-open",
        "state-client-closed",
        "state-matchmaking",
        "state-ready-check",
        "state-champ-select",
        "state-champ-select-skins",
        "state-champ-select-recommended",
        "state-lobby",
        "state-lobby-options",
        "command-result-ok",
        "command-result-error",
        "command-result-rune-pages-full",
        "command-result-skin-not-owned",
        "command-result-recommendation-not-found",
        "command-result-friend-not-found",
    ] {
        round_trip::<AgentMessage>(name);
    }
}

/// Los mensajes del server los escribe el server; el agente guarda el comando como un
/// `serde_json::Value` (con las claves en orden alfabético), así que se comparan por valor.
#[test]
fn los_mensajes_del_server_se_vuelven_a_escribir_con_los_mismos_datos() {
    for name in SERVER_MESSAGES {
        let original = example(name);
        let message: ServerMessage = serde_json::from_str(&original).unwrap();

        assert_eq!(
            serde_json::to_value(&message).unwrap(),
            serde_json::from_str::<serde_json::Value>(&original).unwrap(),
            "{name}.json"
        );
    }
}

#[test]
fn el_parser_del_agente_lee_los_ejemplos_del_server() {
    for name in SERVER_MESSAGES {
        let raw = example(name);

        assert!(ServerMessage::parse(raw.as_bytes()).is_ok(), "{name}.json");
    }
}

#[test]
fn los_comandos_de_los_ejemplos_estan_en_la_lista_blanca() {
    for name in SERVER_MESSAGES
        .iter()
        .filter(|name| name.starts_with("command-"))
    {
        let Ok(ServerMessage::Command { command, .. }) =
            ServerMessage::parse(example(name).as_bytes())
        else {
            panic!("{name}.json no es un comando");
        };

        assert!(AgentCommand::parse(&command).is_ok(), "{name}.json");
    }
}
