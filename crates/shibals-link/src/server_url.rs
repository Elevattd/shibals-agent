//! La dirección del server: `https://host[:puerto]`, o `http://` solo si es esta misma PC.

use std::net::IpAddr;

use rustls::pki_types::ServerName;
use thiserror::Error;

/// Por qué una dirección de server no sirve.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum ServerUrlError {
    /// No empieza con `http://` ni `https://`.
    #[error("la dirección del server tiene que empezar con https://")]
    UnsupportedScheme,
    /// Usa `http://` con un server que no es esta PC: el token viajaría sin cifrar.
    #[error("http:// solo se acepta para el server de esta misma PC; en internet es https://")]
    InsecureRemote,
    /// El host está vacío o tiene caracteres que un host nunca usa.
    #[error("la dirección del server no tiene un host válido")]
    InvalidHost,
    /// El puerto no es un número entre 1 y 65535.
    #[error("el puerto de la dirección del server no es válido")]
    InvalidPort,
    /// Tiene ruta, consulta o usuario: tiene que ser solo el origen.
    #[error("la dirección del server no puede llevar ruta ni usuario")]
    UnexpectedParts,
}

/// Dónde está `shibals-server`. La ruta de cada pedido la ponen los clientes, no la dirección.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerEndpoint {
    secure: bool,
    host: String,
    port: u16,
}

impl ServerEndpoint {
    /// Interpreta `https://host[:puerto]` (o `http://localhost[:puerto]` para desarrollar).
    ///
    /// # Errors
    ///
    /// [`ServerUrlError`] si no tiene esa forma. Un `http://` que no apunta a esta PC se rechaza:
    /// el token de la PC no viaja nunca sin cifrar por internet.
    pub fn parse(raw: &str) -> Result<Self, ServerUrlError> {
        let (secure, rest) = match raw.strip_prefix("https://") {
            Some(rest) => (true, rest),
            None => (
                false,
                raw.strip_prefix("http://")
                    .ok_or(ServerUrlError::UnsupportedScheme)?,
            ),
        };
        let authority = rest.strip_suffix('/').unwrap_or(rest);
        if authority.contains(['/', '?', '#', '@']) {
            return Err(ServerUrlError::UnexpectedParts);
        }
        let (host, port) = split_host_port(authority, secure)?;
        if !is_valid_host(host) {
            return Err(ServerUrlError::InvalidHost);
        }
        if !secure && !is_loopback_host(host) {
            return Err(ServerUrlError::InsecureRemote);
        }
        Ok(Self {
            secure,
            host: host.to_owned(),
            port,
        })
    }

    /// Si se habla con TLS (`https` y `wss`).
    #[must_use]
    pub const fn is_secure(&self) -> bool {
        self.secure
    }

    /// El host, sin puerto ni corchetes.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// El puerto.
    #[must_use]
    pub const fn port(&self) -> u16 {
        self.port
    }

    /// `host[:puerto]` como va en el encabezado `Host` y en la URL (el puerto solo si no es el
    /// del protocolo).
    #[must_use]
    pub fn authority(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        let default_port = if self.secure { 443 } else { 80 };
        if self.port == default_port {
            host
        } else {
            format!("{host}:{}", self.port)
        }
    }

    /// El nombre contra el que se valida el certificado.
    ///
    /// # Errors
    ///
    /// [`ServerUrlError::InvalidHost`] si el host no es un nombre DNS ni una IP.
    pub fn server_name(&self) -> Result<ServerName<'static>, ServerUrlError> {
        ServerName::try_from(self.host.clone()).map_err(|_| ServerUrlError::InvalidHost)
    }

    /// La URL del WebSocket del agente.
    #[must_use]
    pub fn websocket_url(&self, path: &str) -> String {
        let scheme = if self.secure { "wss" } else { "ws" };
        format!("{scheme}://{}{path}", self.authority())
    }

    /// La URL HTTP de una ruta del server (`path` empieza con `/`).
    #[must_use]
    pub fn http_url(&self, path: &str) -> String {
        format!("{}{path}", self.origin())
    }

    /// Si la URL es de este mismo server (mismo esquema, host y puerto). El updater lo exige
    /// antes de bajar un instalador: el token de la PC viaja en ese pedido y nunca va a otro
    /// lado, aunque un `latest.json` trucho apunte a otro host.
    #[must_use]
    pub fn is_own_url(&self, url: &str) -> bool {
        let origin = self.origin();
        url.get(..origin.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(&origin))
            && url
                .get(origin.len()..)
                .is_some_and(|rest| rest.starts_with('/'))
    }

    /// `esquema://host[:puerto]`, sin barra final.
    fn origin(&self) -> String {
        let scheme = if self.secure { "https" } else { "http" };
        format!("{scheme}://{}", self.authority())
    }
}

fn split_host_port(authority: &str, secure: bool) -> Result<(&str, u16), ServerUrlError> {
    let default_port = if secure { 443 } else { 80 };
    if let Some(rest) = authority.strip_prefix('[') {
        let (host, after) = rest.split_once(']').ok_or(ServerUrlError::InvalidHost)?;
        return match after.strip_prefix(':') {
            Some(port) => Ok((host, parse_port(port)?)),
            None if after.is_empty() => Ok((host, default_port)),
            None => Err(ServerUrlError::InvalidHost),
        };
    }
    match authority.split_once(':') {
        Some((host, port)) => Ok((host, parse_port(port)?)),
        None => Ok((authority, default_port)),
    }
}

fn parse_port(raw: &str) -> Result<u16, ServerUrlError> {
    match raw.parse::<u16>() {
        Ok(port) if port > 0 => Ok(port),
        _ => Err(ServerUrlError::InvalidPort),
    }
}

fn is_valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
}

fn is_loopback_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::{ServerEndpoint, ServerUrlError};

    #[test]
    fn acepta_https_con_el_puerto_por_defecto() {
        let endpoint = ServerEndpoint::parse("https://shibals.example.com").unwrap();

        assert!(endpoint.is_secure());
        assert_eq!(endpoint.port(), 443);
        assert_eq!(endpoint.authority(), "shibals.example.com");
        assert_eq!(
            endpoint.websocket_url("/api/agent/ws"),
            "wss://shibals.example.com/api/agent/ws"
        );
    }

    #[test]
    fn acepta_http_solo_para_esta_pc_y_con_puerto() {
        for raw in [
            "http://localhost:8100",
            "http://127.0.0.1:8100/",
            "http://[::1]:8100",
        ] {
            let endpoint = ServerEndpoint::parse(raw).unwrap();

            assert!(!endpoint.is_secure(), "{raw}");
            assert_eq!(endpoint.port(), 8100, "{raw}");
        }
        assert_eq!(
            ServerEndpoint::parse("http://localhost:8100")
                .unwrap()
                .websocket_url("/x"),
            "ws://localhost:8100/x"
        );
    }

    #[test]
    fn el_host_ipv6_va_entre_corchetes_en_el_authority() {
        let endpoint = ServerEndpoint::parse("http://[::1]:8100").unwrap();

        assert_eq!(endpoint.host(), "::1");
        assert_eq!(endpoint.authority(), "[::1]:8100");
    }

    #[test]
    fn rechaza_http_hacia_internet_porque_el_token_viajaria_en_claro() {
        for raw in ["http://shibals.example.com", "http://192.168.0.10:8100"] {
            assert_eq!(
                ServerEndpoint::parse(raw),
                Err(ServerUrlError::InsecureRemote),
                "{raw}"
            );
        }
    }

    #[test]
    fn arma_la_url_http_de_una_ruta() {
        let endpoint = ServerEndpoint::parse("https://shibals.example").unwrap();

        assert_eq!(
            endpoint.http_url("/api/agent/updates/latest.json"),
            "https://shibals.example/api/agent/updates/latest.json"
        );
    }

    #[test]
    fn reconoce_sus_propias_urls() {
        let endpoint = ServerEndpoint::parse("http://localhost:8100").unwrap();

        assert!(endpoint.is_own_url("http://localhost:8100/api/agent/updates/files/a.exe"));
        assert!(endpoint.is_own_url("HTTP://LOCALHOST:8100/x"));
    }

    #[test]
    fn una_url_de_otro_host_puerto_o_esquema_no_es_suya() {
        let endpoint = ServerEndpoint::parse("https://shibals.example").unwrap();

        for url in [
            "https://shibals.example.evil.com/a.exe",
            "https://shibals.example:8443/a.exe",
            "http://shibals.example/a.exe",
            "https://shibals.example@evil.com/a.exe",
            "https://otro.example/a.exe",
            "https://shibals.example",
            "",
        ] {
            assert!(!endpoint.is_own_url(url), "{url}");
        }
    }

    #[test]
    fn rechaza_lo_que_no_es_solo_un_origen() {
        assert_eq!(
            ServerEndpoint::parse("ftp://x.com"),
            Err(ServerUrlError::UnsupportedScheme)
        );
        assert_eq!(
            ServerEndpoint::parse("https://x.com/api"),
            Err(ServerUrlError::UnexpectedParts)
        );
        assert_eq!(
            ServerEndpoint::parse("https://user@x.com"),
            Err(ServerUrlError::UnexpectedParts)
        );
        assert_eq!(
            ServerEndpoint::parse("https://"),
            Err(ServerUrlError::InvalidHost)
        );
        assert_eq!(
            ServerEndpoint::parse("https://x.com:0"),
            Err(ServerUrlError::InvalidPort)
        );
        assert_eq!(
            ServerEndpoint::parse("https://x.com:99999"),
            Err(ServerUrlError::InvalidPort)
        );
        assert_eq!(
            ServerEndpoint::parse("https://x y.com"),
            Err(ServerUrlError::InvalidHost)
        );
    }
}
