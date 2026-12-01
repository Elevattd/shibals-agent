//! Cómo se instaló el agente: desde la Microsoft Store (un paquete MSIX, con identidad de
//! paquete) o con el instalador.
//!
//! Decide dos cosas: el arranque con Windows (ver [`crate::autostart`]) y quién actualiza el
//! agente (en un paquete, la Store; con el instalador, el updater propio).

use windows::Win32::Foundation::{APPMODEL_ERROR_NO_PACKAGE, ERROR_INSUFFICIENT_BUFFER};
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;

/// Cómo se instaló el agente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Packaging {
    /// Paquete MSIX (Microsoft Store): Windows le da identidad de paquete.
    Packaged,
    /// Instalador NSIS, o el `.exe` suelto de desarrollo.
    Unpackaged,
}

/// Cómo se instaló este proceso. Ante una respuesta inesperada de Windows, se toma como
/// [`Packaging::Unpackaged`] (el camino de siempre) y queda en el log.
#[must_use]
pub fn current() -> Packaging {
    let mut length = 0_u32;
    // SAFETY: se pide solo el largo (buffer nulo y largo 0); `length` vive durante la llamada.
    let result = unsafe { GetCurrentPackageFullName(&raw mut length, None) };
    match result {
        ERROR_INSUFFICIENT_BUFFER => Packaging::Packaged,
        APPMODEL_ERROR_NO_PACKAGE => Packaging::Unpackaged,
        other => {
            tracing::warn!(
                code = other.0,
                "no se pudo saber si el agente es un paquete"
            );
            Packaging::Unpackaged
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Packaging, current};

    #[test]
    fn los_tests_corren_fuera_de_un_paquete() {
        assert_eq!(current(), Packaging::Unpackaged);
    }
}
