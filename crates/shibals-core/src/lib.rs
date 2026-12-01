//! Casos de uso del agente de Shibals Lobby y los puertos (traits) que necesitan de afuera.
//!
//! Solo depende de `shibals-domain`: el LCU, Windows, el server y el reloj llegan por los traits
//! de [`ports`], y los arma `app/composition.rs`.
#![forbid(unsafe_code)]

pub mod apply_recommended_runes;
pub mod apply_rune_page;
pub mod auto_accept;
pub mod client_command;
pub mod heartbeat_policy;
pub mod link_supervisor;
pub mod lobby_command;
pub mod lobby_memory;
pub mod pair_device;
pub mod ports;
pub mod race;
pub mod recommendations_cache;
pub mod reconnect_policy;
pub mod report_state;
pub mod route_command;
pub mod select_skin;
pub mod update_policy;
pub mod watch_client;

#[cfg(test)]
mod test_support;
