//! TCP, con TLS si la dirección es `https`: la base de los pedidos HTTP y del WebSocket.
//!
//! El certificado del server se valida contra las raíces públicas de Mozilla (`webpki-roots`),
//! sin excepciones: el token de la PC viaja en esta conexión.

use std::sync::Arc;

use rustls::{ClientConfig, RootCertStore};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

use crate::error::LinkAdapterError;
use crate::server_url::ServerEndpoint;

/// Un flujo de bytes con el server, con o sin TLS.
pub trait Io: AsyncRead + AsyncWrite + Unpin {}

impl<T: AsyncRead + AsyncWrite + Unpin> Io for T {}

/// El flujo abierto. Va en una caja para que el HTTP y el WebSocket no tengan que saber si hay
/// TLS (se abre una conexión por pedido o por sesión: no es el camino caliente).
pub type Stream = Box<dyn Io>;

/// Configuración TLS con las raíces públicas. Solo se arma si la dirección es `https`.
///
/// # Errors
///
/// [`LinkAdapterError::Tls`] si `rustls` no acepta la configuración.
pub fn client_config() -> Result<Arc<ClientConfig>, LinkAdapterError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let roots = RootCertStore {
        roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// Abre la conexión con el server: TCP y, si corresponde, TLS.
///
/// # Errors
///
/// [`LinkAdapterError::Io`] si no se pudo conectar o el certificado no es válido.
pub async fn connect(
    endpoint: &ServerEndpoint,
    tls: Option<&Arc<ClientConfig>>,
) -> Result<Stream, LinkAdapterError> {
    let tcp = TcpStream::connect((endpoint.host(), endpoint.port())).await?;
    tcp.set_nodelay(true)?;
    let Some(config) = tls else {
        return Ok(Box::new(tcp));
    };
    let server_name = endpoint.server_name()?;
    let stream = TlsConnector::from(Arc::clone(config))
        .connect(server_name, tcp)
        .await?;
    Ok(Box::new(stream))
}

#[cfg(test)]
mod tests {
    use super::client_config;

    #[test]
    fn la_configuracion_tls_con_raices_publicas_se_arma() {
        assert!(client_config().is_ok());
    }
}
