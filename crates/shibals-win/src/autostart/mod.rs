//! Arrancar con Windows, según cómo se instaló el agente:
//!
//! - **Con el instalador:** el valor `Run` de `HKCU` ([`run_key`]).
//! - **Desde la Microsoft Store (MSIX):** la tarea de inicio que declara el manifiesto del
//!   paquete ([`startup_task`]). En un paquete, lo que se escribe en `HKCU` queda en el registro
//!   privado del paquete y Windows no lo lee al iniciar sesión, por eso no sirve el `Run`.
//!
//! La bandeja usa estas tres funciones sin saber cuál de los dos caminos se toma.

mod run_key;
mod startup_task;

use std::path::Path;

use crate::error::WinError;
use crate::packaging::{self, Packaging};

pub use run_key::run_command;

/// Si el arranque con Windows está activado.
///
/// # Errors
///
/// [`WinError::Api`] si Windows no deja leer el registro o la tarea de inicio.
pub fn is_enabled() -> Result<bool, WinError> {
    match packaging::current() {
        Packaging::Packaged => startup_task::is_enabled(),
        Packaging::Unpackaged => run_key::is_enabled(),
    }
}

/// Activa el arranque con Windows para este `.exe` (en un paquete, el `.exe` lo fija el
/// manifiesto y la ruta no se usa).
///
/// # Errors
///
/// [`WinError::PathTooLong`], [`WinError::StartupDisabledByUser`] (el usuario la apagó desde el
/// Administrador de tareas: solo él la puede volver a prender) o [`WinError::Api`].
pub fn enable(exe: &Path) -> Result<(), WinError> {
    match packaging::current() {
        Packaging::Packaged => startup_task::enable(),
        Packaging::Unpackaged => run_key::enable(exe),
    }
}

/// Desactiva el arranque con Windows. Si ya estaba desactivado, no hace nada.
///
/// # Errors
///
/// [`WinError::Api`] si Windows no deja borrar el valor o apagar la tarea.
pub fn disable() -> Result<(), WinError> {
    match packaging::current() {
        Packaging::Packaged => startup_task::disable(),
        Packaging::Unpackaged => run_key::disable(),
    }
}
