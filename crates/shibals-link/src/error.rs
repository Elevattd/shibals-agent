//! Errores del adaptador del server y cómo se traducen a los puertos.

use hyper::StatusCode;
use shibals_core::ports::{LinkError, PairingError};
use thiserror::Error;
use tokio_tungstenite::tungstenite;

use crate::server_url::ServerUrlError;

/// Error técnico del adaptador. Su texto nunca incluye tokens ni secretos.
#[derive(Debug, Error)]
pub enum LinkAdapterError {
    /// La dirección del server no sirve.
    #[error("dirección del server: {0}")]
    Url(#[from] ServerUrlError),
    /// No se pudo armar la configuración TLS.
    #[error("configuración TLS: {0}")]
    Tls(#[from] rustls::Error),
    /// Falló la conexión TCP o TLS.
    #[error("conexión con el server: {0}")]
    Io(#[from] std::io::Error),
    /// El server no contestó a tiempo.
    #[error("el server no contestó a tiempo")]
    Timeout,
    /// Falló el WebSocket.
    #[error("WebSocket del server: {0}")]
    WebSocket(Box<tungstenite::Error>),
    /// No hay conexión abierta.
    #[error("no hay conexión con el server")]
    NotConnected,
    /// Falló el pedido HTTP.
    #[error("HTTP con el server: {0}")]
    Http(#[from] hyper::Error),
    /// No se pudo armar el pedido HTTP.
    #[error("pedido HTTP inválido: {0}")]
    Request(#[from] hyper::http::Error),
    /// El server contestó con este estado.
    #[error("el server contestó {0}")]
    Status(StatusCode),
    /// La respuesta no se pudo leer o pasó el tope de tamaño.
    #[error("respuesta del server ilegible o demasiado grande")]
    Body,
    /// La respuesta no es el JSON del contrato.
    #[error("JSON del server: {0}")]
    Json(#[from] serde_json::Error),
    /// La respuesta es un JSON válido pero con un valor que no se acepta.
    #[error("la respuesta del server tiene un valor inválido")]
    InvalidResponse,
    /// El token no forma un encabezado HTTP válido.
    #[error("el token no forma un encabezado válido")]
    InvalidHeader,
}

impl From<tungstenite::Error> for LinkAdapterError {
    fn from(error: tungstenite::Error) -> Self {
        Self::WebSocket(Box::new(error))
    }
}

impl LinkAdapterError {
    /// El estado HTTP con el que el server rechazó el upgrade del WebSocket, si fue eso.
    #[must_use]
    pub fn rejected_with(&self) -> Option<StatusCode> {
        match self {
            Self::WebSocket(error) => match error.as_ref() {
                tungstenite::Error::Http(response) => Some(response.status()),
                _ => None,
            },
            Self::Status(status) => Some(*status),
            _ => None,
        }
    }
}

impl From<LinkAdapterError> for LinkError {
    fn from(error: LinkAdapterError) -> Self {
        if error.rejected_with() == Some(StatusCode::UNAUTHORIZED) {
            return Self::Unauthorized;
        }
        match error {
            LinkAdapterError::NotConnected
            | LinkAdapterError::WebSocket(_)
            | LinkAdapterError::Body => Self::Disconnected,
            _ => Self::Unreachable,
        }
    }
}

impl From<LinkAdapterError> for PairingError {
    fn from(error: LinkAdapterError) -> Self {
        match error {
            LinkAdapterError::Json(_)
            | LinkAdapterError::InvalidResponse
            | LinkAdapterError::InvalidHeader
            | LinkAdapterError::Request(_) => Self::UnexpectedResponse,
            LinkAdapterError::Status(status)
                if status.is_client_error() && status.as_u16() != 429 =>
            {
                Self::UnexpectedResponse
            }
            _ => Self::Unreachable,
        }
    }
}

#[cfg(test)]
mod tests {
    use hyper::StatusCode;
    use shibals_core::ports::{LinkError, PairingError};

    use super::LinkAdapterError;

    #[test]
    fn un_401_al_conectar_es_unauthorized() {
        let error = LinkAdapterError::Status(StatusCode::UNAUTHORIZED);

        assert_eq!(LinkError::from(error), LinkError::Unauthorized);
    }

    #[test]
    fn un_503_o_un_corte_de_red_son_unreachable() {
        assert_eq!(
            LinkError::from(LinkAdapterError::Status(StatusCode::SERVICE_UNAVAILABLE)),
            LinkError::Unreachable
        );
        assert_eq!(
            LinkError::from(LinkAdapterError::Timeout),
            LinkError::Unreachable
        );
    }

    #[test]
    fn el_limite_de_pedidos_de_la_vinculacion_se_reintenta() {
        assert_eq!(
            PairingError::from(LinkAdapterError::Status(StatusCode::TOO_MANY_REQUESTS)),
            PairingError::Unreachable
        );
        assert_eq!(
            PairingError::from(LinkAdapterError::Status(StatusCode::BAD_REQUEST)),
            PairingError::UnexpectedResponse
        );
    }
}
