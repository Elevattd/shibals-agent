//! Errores del adaptador del LCU y cómo se traducen al puerto.

use hyper::StatusCode;
use shibals_core::ports::LcuError;
use thiserror::Error;
use tokio_tungstenite::tungstenite;

use crate::wamp::WampError;

/// Error técnico del adaptador. Su texto nunca incluye la clave del LCU.
#[derive(Debug, Error)]
pub enum LcuAdapterError {
    /// La raíz de Riot versionada (`certs/riotgames.pem`) no es un certificado válido.
    #[error("la raíz de Riot no es un certificado válido")]
    InvalidRootCertificate,
    /// No se pudo armar la configuración TLS.
    #[error("configuración TLS: {0}")]
    Tls(#[from] rustls::Error),
    /// Falló la conexión TCP o TLS con `127.0.0.1`.
    #[error("conexión con el LCU: {0}")]
    Io(#[from] std::io::Error),
    /// El LCU no contestó a tiempo.
    #[error("el LCU no contestó a tiempo")]
    Timeout,
    /// Falló el WebSocket de eventos.
    #[error("WebSocket del LCU: {0}")]
    WebSocket(Box<tungstenite::Error>),
    /// Se cerró el WebSocket de eventos.
    #[error("el LCU cerró el WebSocket")]
    Closed,
    /// Falló el pedido HTTP.
    #[error("HTTP con el LCU: {0}")]
    Http(#[from] hyper::Error),
    /// No se pudo armar el pedido HTTP.
    #[error("pedido HTTP inválido: {0}")]
    Request(#[from] hyper::http::Error),
    /// El LCU contestó con un estado que no es 2xx.
    #[error("el LCU contestó {0}")]
    Status(StatusCode),
    /// La respuesta no se pudo leer o pasó el tope de tamaño.
    #[error("respuesta del LCU ilegible o demasiado grande")]
    Body,
    /// La respuesta no es el JSON esperado.
    #[error("JSON del LCU: {0}")]
    Json(#[from] serde_json::Error),
    /// Un mensaje WAMP no tiene la forma esperada.
    #[error("WAMP: {0}")]
    Wamp(#[from] WampError),
    /// La clave no forma un encabezado HTTP válido.
    #[error("la clave del LCU no forma un encabezado válido")]
    InvalidHeader,
    /// No se pudo vigilar la carpeta del `lockfile`.
    #[error("vigilante del lockfile: {0}")]
    Watch(#[from] notify::Error),
}

impl From<tungstenite::Error> for LcuAdapterError {
    fn from(error: tungstenite::Error) -> Self {
        Self::WebSocket(Box::new(error))
    }
}

impl From<LcuAdapterError> for LcuError {
    fn from(error: LcuAdapterError) -> Self {
        match error {
            LcuAdapterError::Io(_) | LcuAdapterError::Timeout | LcuAdapterError::Http(_) => {
                Self::Unreachable
            }
            LcuAdapterError::InvalidRootCertificate | LcuAdapterError::Tls(_) => Self::Rejected,
            LcuAdapterError::Status(status) if is_auth_rejection(status) => Self::Rejected,
            LcuAdapterError::WebSocket(_) | LcuAdapterError::Closed => Self::Disconnected,
            LcuAdapterError::Status(_)
            | LcuAdapterError::Request(_)
            | LcuAdapterError::Body
            | LcuAdapterError::Json(_)
            | LcuAdapterError::Wamp(_)
            | LcuAdapterError::InvalidHeader
            | LcuAdapterError::Watch(_) => Self::UnexpectedResponse,
        }
    }
}

fn is_auth_rejection(status: StatusCode) -> bool {
    status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN
}
