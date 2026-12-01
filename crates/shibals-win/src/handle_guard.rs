//! Cierra un `HANDLE` de Windows al soltarlo.

use windows::Win32::Foundation::{CloseHandle, HANDLE};

/// Dueño de un `HANDLE` abierto: lo cierra una sola vez, al soltarlo.
pub struct HandleGuard(HANDLE);

impl HandleGuard {
    /// Toma un `HANDLE` válido recién abierto. No usar con pseudo-handles
    /// (`GetCurrentProcess`), que no se cierran.
    pub const fn new(handle: HANDLE) -> Self {
        Self(handle)
    }

    /// El `HANDLE`, prestado mientras viva el guard.
    pub const fn get(&self) -> HANDLE {
        self.0
    }
}

impl Drop for HandleGuard {
    fn drop(&mut self) {
        // SAFETY: el HANDLE lo abrió quien creó el guard, es válido y nadie más lo cierra:
        // el guard es su único dueño y `drop` corre una sola vez.
        let closed = unsafe { CloseHandle(self.0) };
        if let Err(error) = closed {
            tracing::warn!(%error, "no se pudo cerrar un HANDLE");
        }
    }
}
