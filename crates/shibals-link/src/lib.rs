//! Canal con `shibals-server`: la vinculación por HTTP y el WebSocket saliente, con
//! TLS contra las raíces públicas. Implementa los puertos `PairingApi` y `ServerLink` del core.
//!
//! Los pedidos tienen ruta fija: no existe un `request(método, ruta)` público. El token de la PC
//! viaja solo en el `Authorization` y nunca se escribe en los logs.
#![forbid(unsafe_code)]

pub mod error;
pub mod pairing_client;
pub mod server_url;
pub mod ws_link;

mod bearer_auth;
mod transport;
