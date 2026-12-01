//! Dónde guarda el agente sus datos: `%LOCALAPPDATA%\Shibals`.

use std::path::PathBuf;

use crate::startup_error::StartupError;

/// Variable de Windows con la carpeta local del usuario.
const LOCAL_APP_DATA_VAR: &str = "LOCALAPPDATA";

/// Carpeta del agente dentro de `%LOCALAPPDATA%`.
const APP_DIR: &str = "Shibals";

/// Archivo del token de la PC (cifrado con DPAPI).
const DEVICE_FILE: &str = "device.bin";

/// `%LOCALAPPDATA%\Shibals\device.bin`.
///
/// # Errors
///
/// [`StartupError::NoLocalAppData`] si Windows no define `LOCALAPPDATA`.
pub fn device_file() -> Result<PathBuf, StartupError> {
    let base = std::env::var_os(LOCAL_APP_DATA_VAR).ok_or(StartupError::NoLocalAppData)?;
    Ok(PathBuf::from(base).join(APP_DIR).join(DEVICE_FILE))
}
