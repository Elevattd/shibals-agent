//! Recorte de la memoria del proceso (`K32EmptyWorkingSet`) al dormirse en partida.

use shibals_core::ports::PowerControl;
use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows::Win32::System::Threading::GetCurrentProcess;

use crate::error::WinError;

/// Saca del working set las páginas del proceso que no se están usando. Windows las vuelve a
/// traer si hacen falta; mientras tanto la memoria queda para el juego.
///
/// # Errors
///
/// [`WinError`] si Windows rechaza el pedido.
pub fn trim_working_set() -> Result<(), WinError> {
    // SAFETY: el pseudo-handle del proceso actual es siempre válido y tiene los permisos
    // `PROCESS_SET_QUOTA` y `PROCESS_QUERY_INFORMATION` que pide la función.
    unsafe { K32EmptyWorkingSet(GetCurrentProcess()) }
        .ok()
        .map_err(|source| WinError::api("K32EmptyWorkingSet", source))
}

/// `PowerControl` de Windows.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsPowerControl;

impl PowerControl for WindowsPowerControl {
    fn trim_memory(&self) {
        if let Err(error) = trim_working_set() {
            tracing::warn!(%error, "no se pudo recortar la memoria");
        }
    }
}
