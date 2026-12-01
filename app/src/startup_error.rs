//! Por qué el agente no pudo arrancar.

use thiserror::Error;

/// Error de arranque (lo único que puede terminar el proceso a propósito).
#[derive(Debug, Error)]
pub enum StartupError {
    /// Falta `%LOCALAPPDATA%`, donde van los logs.
    #[error("no está definida la variable LOCALAPPDATA")]
    NoLocalAppData,
    /// No se pudo crear la carpeta de logs.
    #[error("carpeta de logs: {0}")]
    LogDir(std::io::Error),
    /// No se pudo abrir el archivo de logs.
    #[error("archivo de logs: {0}")]
    LogAppender(#[from] tracing_appender::rolling::InitError),
    /// Ya había un suscriptor de `tracing`.
    #[error("logs: {0}")]
    Logging(Box<dyn std::error::Error + Send + Sync>),
    /// No se pudo crear el runtime de `tokio`.
    #[error("runtime: {0}")]
    Runtime(std::io::Error),
    /// No se pudo crear el hilo del agente.
    #[error("hilo del agente: {0}")]
    AgentThread(std::io::Error),
    /// Tauri no pudo arrancar.
    #[error("tauri: {0}")]
    Tauri(#[from] tauri::Error),
}
