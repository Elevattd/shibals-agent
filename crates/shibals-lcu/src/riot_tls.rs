//! TLS con el LCU: se confía **solo** en la raíz de Riot y solo para `127.0.0.1`.
//!
//! El LCU presenta un certificado firmado por la raíz de Riot (`certs/riotgames.pem`, pública).
//! Este verificador revisa la cadena contra esa única raíz y, en vez del nombre, exige que la
//! conexión sea a la IP de loopback: no depende de que Riot mantenga `127.0.0.1` en el SAN (hoy
//! lo trae). Nunca "aceptar cualquier certificado".

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName, TrustAnchor, UnixTime};
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, SignatureScheme};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use crate::error::LcuAdapterError;

/// Raíz de Riot Games, pública.
const RIOT_ROOT_PEM: &[u8] = include_bytes!("../certs/riotgames.pem");

/// Configuración TLS para hablar con el LCU.
///
/// # Errors
///
/// [`LcuAdapterError::InvalidRootCertificate`] si la raíz versionada no es válida, o
/// [`LcuAdapterError::Tls`] si `rustls` no acepta la configuración.
pub fn client_config() -> Result<Arc<ClientConfig>, LcuAdapterError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = RiotRootVerifier::new(&provider)?;
    let config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// Abre TCP + TLS con el LCU en `127.0.0.1:<port>`.
///
/// # Errors
///
/// [`LcuAdapterError::Io`] si no se pudo conectar o el certificado no es de Riot.
pub async fn connect(
    port: u16,
    config: Arc<ClientConfig>,
) -> Result<TlsStream<TcpStream>, LcuAdapterError> {
    let loopback = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let tcp = TcpStream::connect((loopback, port)).await?;
    tcp.set_nodelay(true)?;
    let stream = TlsConnector::from(config)
        .connect(ServerName::from(loopback), tcp)
        .await?;
    Ok(stream)
}

/// Verifica la cadena contra la raíz de Riot y que el destino sea la IP de loopback.
#[derive(Debug)]
struct RiotRootVerifier {
    anchors: Vec<TrustAnchor<'static>>,
    algorithms: WebPkiSupportedAlgorithms,
}

impl RiotRootVerifier {
    fn new(provider: &CryptoProvider) -> Result<Self, LcuAdapterError> {
        let root = CertificateDer::from_pem_slice(RIOT_ROOT_PEM)
            .map_err(|_| LcuAdapterError::InvalidRootCertificate)?;
        let anchor = webpki::anchor_from_trusted_cert(&root)
            .map_err(|_| LcuAdapterError::InvalidRootCertificate)?
            .to_owned();
        Ok(Self {
            anchors: vec![anchor],
            algorithms: provider.signature_verification_algorithms,
        })
    }
}

impl ServerCertVerifier for RiotRootVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        if !is_loopback(server_name) {
            return Err(rustls::Error::InvalidCertificate(
                CertificateError::NotValidForName,
            ));
        }
        let certificate = webpki::EndEntityCert::try_from(end_entity)
            .map_err(|_| rustls::Error::InvalidCertificate(CertificateError::BadEncoding))?;
        certificate
            .verify_for_usage(
                self.algorithms.all,
                &self.anchors,
                intermediates,
                now,
                webpki::KeyUsage::server_auth(),
                None,
                None,
            )
            .map_err(|error| {
                tracing::warn!(%error, "el LCU presentó un certificado que no es de Riot");
                rustls::Error::InvalidCertificate(CertificateError::UnknownIssuer)
            })?;
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

fn is_loopback(server_name: &ServerName<'_>) -> bool {
    match server_name {
        ServerName::IpAddress(ip) => IpAddr::from(*ip).is_loopback(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};

    use rustls::pki_types::ServerName;

    use super::{client_config, is_loopback};

    #[test]
    fn la_raiz_de_riot_versionada_es_un_certificado_valido() {
        assert!(client_config().is_ok());
    }

    #[test]
    fn solo_acepta_la_ip_de_loopback_como_destino() {
        let loopback = ServerName::from(IpAddr::V4(Ipv4Addr::LOCALHOST));
        let lan = ServerName::from(IpAddr::V4(Ipv4Addr::new(192, 168, 0, 10)));
        let host = ServerName::try_from("riotgames.com").unwrap();

        assert!(is_loopback(&loopback));
        assert!(!is_loopback(&lan));
        assert!(!is_loopback(&host));
    }
}
