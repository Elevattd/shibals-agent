//! Logs a archivo en `%LOCALAPPDATA%\Shibals\logs`: rotación diaria, 3 archivos, 1 MB por día
//! como mucho, nivel `info`. Nunca la clave del LCU.

use std::path::PathBuf;
use std::sync::Mutex;

use tracing::Level;
use tracing_appender::rolling::{RollingFileAppender, Rotation};

use crate::capped_daily_writer::CappedDailyWriter;
use crate::startup_error::StartupError;

/// Variable de Windows con la carpeta local del usuario.
const LOCAL_APP_DATA_VAR: &str = "LOCALAPPDATA";
/// Carpeta de logs dentro de `%LOCALAPPDATA%`.
const LOG_SUBDIR: &str = r"Shibals\logs";
/// Prefijo de cada archivo (`agent.2026-11-22.log`).
const LOG_PREFIX: &str = "agent";
/// Extensión de cada archivo.
const LOG_SUFFIX: &str = "log";
/// Archivos que se guardan (uno por día).
const MAX_LOG_FILES: usize = 3;
/// Tope por archivo (por día).
const MAX_DAILY_BYTES: u64 = 1_048_576;
/// Variable de entorno para subir el nivel a `debug` (para medir).
const LEVEL_VAR: &str = "SHIBALS_LOG";

/// Prepara los logs. Escribe en el momento (sin hilo propio): son pocos.
///
/// # Errors
///
/// [`StartupError`] si no se pudo crear la carpeta o el archivo.
pub fn init() -> Result<(), StartupError> {
    let dir = log_dir()?;
    std::fs::create_dir_all(&dir).map_err(StartupError::LogDir)?;
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(LOG_PREFIX)
        .filename_suffix(LOG_SUFFIX)
        .max_log_files(MAX_LOG_FILES)
        .build(&dir)?;
    let writer = Mutex::new(CappedDailyWriter::new(appender, MAX_DAILY_BYTES));
    tracing_subscriber::fmt()
        .with_writer(writer)
        .with_max_level(level())
        .with_target(false)
        .try_init()
        .map_err(StartupError::Logging)
}

fn log_dir() -> Result<PathBuf, StartupError> {
    let base = std::env::var_os(LOCAL_APP_DATA_VAR).ok_or(StartupError::NoLocalAppData)?;
    Ok(PathBuf::from(base).join(LOG_SUBDIR))
}

fn level() -> Level {
    match std::env::var(LEVEL_VAR) {
        Ok(value) if value.eq_ignore_ascii_case("debug") => Level::DEBUG,
        _ => Level::INFO,
    }
}
