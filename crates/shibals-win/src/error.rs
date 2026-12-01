//! Errores de las APIs de Windows.

use thiserror::Error;

/// Una llamada a Windows falló.
#[derive(Debug, Error)]
pub enum WinError {
    /// La API devolvió error (con el código de Windows).
    #[error("{api}: {source}")]
    Api {
        /// Qué función falló.
        api: &'static str,
        /// El error de Windows.
        source: windows::core::Error,
    },
    /// `ShellExecute` no pudo abrir la página (código de error de 32 o menos).
    #[error("no se pudo abrir el navegador (código {0})")]
    OpenUrl(isize),
    /// Los datos para DPAPI son más grandes de lo que admite (4 GB).
    #[error("los datos son demasiado grandes")]
    BlobTooLarge,
    /// La dirección no es `http(s)`: no se abre.
    #[error("la dirección no es una página web segura")]
    UnsafeUrl,
    /// La ruta del `.exe` es más larga de lo que admite el registro.
    #[error("la ruta del programa es demasiado larga")]
    PathTooLong,
    /// El usuario apagó el arranque con Windows desde Windows (Administrador de tareas): la app
    /// no lo puede volver a prender.
    #[error(
        "el arranque con Windows se apagó desde Windows: prendelo desde el Administrador de tareas"
    )]
    StartupDisabledByUser,
}

impl WinError {
    /// Arma el error de una API con nombre.
    #[must_use]
    pub const fn api(api: &'static str, source: windows::core::Error) -> Self {
        Self::Api { api, source }
    }
}
