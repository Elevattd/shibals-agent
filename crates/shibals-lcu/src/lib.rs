//! Adaptador del cliente de LoL (LCU API): encuentra la instalación, vigila el `lockfile`, y
//! habla HTTPS y WebSocket WAMP con `127.0.0.1` confiando solo en la raíz de Riot.
//!
//! Los endpoints y eventos viven solo
//! acá: si un parche los cambia, se arregla en este crate.
#![forbid(unsafe_code)]

pub mod error;
pub mod install_dir;
pub mod lcu_adapter;
pub mod lockfile_locator;
pub mod wamp;

mod event_socket;
mod http_client;
mod lcu_auth;
mod riot_tls;
mod wall_clock;
