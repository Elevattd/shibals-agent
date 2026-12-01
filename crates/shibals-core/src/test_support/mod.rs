//! Fakes en memoria de los puertos, para los tests.
#![allow(
    clippy::large_types_passed_by_value,
    clippy::large_enum_variant,
    reason = "dobles de test: el estado con la champ select (~1 kB) se copia por simpleza"
)]

pub mod fake_clock;
pub mod fake_desktop;
pub mod fake_lcu;
pub mod fake_lcu_locator;
pub mod fake_lcu_relay;
pub mod fake_pairing_api;
pub mod fake_power_control;
pub mod fake_relay_inbox;
pub mod fake_server_link;
pub mod fake_status_feed;
pub mod fake_token_vault;
pub mod manual_clock;
