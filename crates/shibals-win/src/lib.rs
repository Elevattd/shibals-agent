//! APIs de Windows del agente: modo eficiencia, recorte de memoria, búsqueda de procesos, DPAPI,
//! abrir el navegador y arrancar con Windows.
//!
//! Es el **único** crate con `unsafe`: cada bloque lleva su
//! `// SAFETY:` y una función segura lo envuelve. Afuera solo se ven funciones seguras.
#![deny(unsafe_op_in_unsafe_fn)]

pub mod autostart;
pub mod dpapi_vault;
pub mod efficiency_mode;
pub mod error;
pub mod open_url;
pub mod process_probe;
pub mod working_set;

mod handle_guard;
