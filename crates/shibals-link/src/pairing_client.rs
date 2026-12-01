//! El HTTP de la vinculación: `POST /api/agent/pairings` y `GET /api/agent/pairings/:id`.
//! Sin sesión ni cookies: la consulta va con el `pollSecret` como `Bearer`.

use std::sync::Arc;
use std::time::Duration;

use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Bytes;
use hyper::header::{ACCEPT, AUTHORIZATION, CONTENT_TYPE, HOST, HeaderValue};
use hyper::{Method, Request, StatusCode};
use hyper_util::rt::TokioIo;
use rustls::ClientConfig;
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use shibals_core::ports::{PairingApi, PairingError};
use shibals_domain::device_token::DeviceToken;
use shibals_domain::pairing::{PairingPoll, PairingTicket};
use tokio::time::timeout;

use crate::bearer_auth::bearer_authorization;
use crate::error::LinkAdapterError;
use crate::server_url::ServerEndpoint;
use crate::transport;

/// Ruta base de la vinculación del lado del agente.
const PAIRINGS_PATH: &str = "/api/agent/pairings";

/// Tope de una respuesta (las del contrato miden unos cientos de bytes).
const MAX_RESPONSE_BYTES: usize = 16_384;

/// Tope de un pedido entero, de conectar a leer la respuesta.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// Largo máximo de lo que el server manda para mostrar o para armar una ruta.
const MAX_FIELD_CHARS: usize = 2_048;

/// Cota del intervalo entre consultas que se acepta del server, en segundos.
const MAX_INTERVAL_SECONDS: u64 = 60;

/// Intervalo si el server manda uno que no sirve.
const DEFAULT_INTERVAL: Duration = Duration::from_secs(3);

/// Respuesta de `POST /api/agent/pairings`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartResponse {
    pairing_id: String,
    user_code: String,
    poll_secret: String,
    interval: u64,
    verification_url: String,
}

/// Respuesta de `GET /api/agent/pairings/:id`.
#[derive(Deserialize)]
#[serde(
    tag = "status",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
enum PollResponse {
    Pending,
    Confirmed { device_token: String },
}

/// Cliente HTTP de la vinculación. Abre una conexión por pedido: son pocos (un código y una
/// consulta cada 3 s mientras el dueño confirma) y así no queda nada vivo después.
pub struct PairingClient {
    endpoint: ServerEndpoint,
    tls: Option<Arc<ClientConfig>>,
}

impl PairingClient {
    /// Cliente para este server. Con `https` arma la configuración TLS una sola vez.
    ///
    /// # Errors
    ///
    /// [`LinkAdapterError::Tls`] si `rustls` no acepta la configuración.
    pub fn new(endpoint: ServerEndpoint) -> Result<Self, LinkAdapterError> {
        let tls = if endpoint.is_secure() {
            Some(transport::client_config()?)
        } else {
            None
        };
        Ok(Self { endpoint, tls })
    }

    async fn request(
        &self,
        method: Method,
        path: &str,
        authorization: Option<HeaderValue>,
        body: Bytes,
    ) -> Result<(StatusCode, Bytes), LinkAdapterError> {
        timeout(
            REQUEST_TIMEOUT,
            self.exchange(method, path, authorization, body),
        )
        .await
        .map_err(|_| LinkAdapterError::Timeout)?
    }

    async fn exchange(
        &self,
        method: Method,
        path: &str,
        authorization: Option<HeaderValue>,
        body: Bytes,
    ) -> Result<(StatusCode, Bytes), LinkAdapterError> {
        let stream = transport::connect(&self.endpoint, self.tls.as_ref()).await?;
        let (mut sender, connection) =
            hyper::client::conn::http1::handshake(TokioIo::new(stream)).await?;
        let mut builder = Request::builder()
            .method(method)
            .uri(path)
            .header(HOST, self.endpoint.authority())
            .header(ACCEPT, "application/json");
        if let Some(authorization) = authorization {
            builder = builder.header(AUTHORIZATION, authorization);
        }
        if !body.is_empty() {
            builder = builder.header(CONTENT_TYPE, "application/json");
        }
        let request = builder.body(Full::new(body))?;
        // El pedido y la conexión avanzan juntos; al terminar el pedido se suelta `sender` y la
        // conexión se cierra sola.
        let exchange = async move {
            let response = sender.send_request(request).await?;
            let status = response.status();
            let collected = Limited::new(response.into_body(), MAX_RESPONSE_BYTES)
                .collect()
                .await
                .map_err(|_| LinkAdapterError::Body)?;
            Ok::<_, LinkAdapterError>((status, collected.to_bytes()))
        };
        let (result, closed) = tokio::join!(exchange, connection);
        if let Err(error) = closed {
            tracing::debug!(%error, "la conexión HTTP con el server terminó con error");
        }
        result
    }

    async fn start_pairing(&self, device_name: &str) -> Result<PairingTicket, LinkAdapterError> {
        let body = serde_json::to_vec(&serde_json::json!({ "deviceName": device_name }))?;
        let (status, bytes) = self
            .request(Method::POST, PAIRINGS_PATH, None, Bytes::from(body))
            .await?;
        if status != StatusCode::CREATED {
            return Err(LinkAdapterError::Status(status));
        }
        ticket_from(serde_json::from_slice(&bytes)?)
    }

    async fn poll_pairing(&self, ticket: &PairingTicket) -> Result<PairingPoll, LinkAdapterError> {
        if !is_path_safe(&ticket.pairing_id) {
            return Err(LinkAdapterError::InvalidResponse);
        }
        let path = format!("{PAIRINGS_PATH}/{}", ticket.pairing_id);
        let authorization = bearer_authorization(ticket.poll_secret.expose_secret())?;
        let (status, bytes) = self
            .request(Method::GET, &path, Some(authorization), Bytes::new())
            .await?;
        match status {
            StatusCode::OK => poll_from(serde_json::from_slice(&bytes)?),
            StatusCode::NOT_FOUND => Ok(PairingPoll::Gone),
            other => Err(LinkAdapterError::Status(other)),
        }
    }
}

impl PairingApi for PairingClient {
    async fn start(&mut self, device_name: &str) -> Result<PairingTicket, PairingError> {
        self.start_pairing(device_name).await.map_err(|error| {
            tracing::warn!(%error, "no se pudo pedir un código de vinculación");
            PairingError::from(error)
        })
    }

    async fn poll(&mut self, ticket: &PairingTicket) -> Result<PairingPoll, PairingError> {
        self.poll_pairing(ticket).await.map_err(|error| {
            tracing::debug!(%error, "no se pudo consultar la vinculación");
            PairingError::from(error)
        })
    }
}

/// Pasa la respuesta del server al tipo del dominio, validando lo que se va a mostrar, abrir en
/// el navegador o poner en una ruta.
fn ticket_from(response: StartResponse) -> Result<PairingTicket, LinkAdapterError> {
    let valid_page = response.verification_url.len() <= MAX_FIELD_CHARS
        && (response.verification_url.starts_with("https://")
            || response.verification_url.starts_with("http://"))
        && response
            .verification_url
            .chars()
            .all(|c| c.is_ascii_graphic());
    let valid_code = !response.user_code.is_empty()
        && response.user_code.len() <= 16
        && response
            .user_code
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !valid_page || !valid_code || !is_path_safe(&response.pairing_id) {
        return Err(LinkAdapterError::InvalidResponse);
    }
    let interval = match response.interval {
        1..=MAX_INTERVAL_SECONDS => Duration::from_secs(response.interval),
        _ => DEFAULT_INTERVAL,
    };
    Ok(PairingTicket {
        pairing_id: response.pairing_id,
        user_code: response.user_code,
        poll_secret: SecretString::from(response.poll_secret),
        interval,
        verification_url: response.verification_url,
    })
}

fn poll_from(response: PollResponse) -> Result<PairingPoll, LinkAdapterError> {
    match response {
        PollResponse::Pending => Ok(PairingPoll::Pending),
        PollResponse::Confirmed { device_token } => {
            let token =
                DeviceToken::new(device_token).map_err(|_| LinkAdapterError::InvalidResponse)?;
            Ok(PairingPoll::Confirmed(token))
        }
    }
}

/// Si el identificador se puede poner en una ruta sin escapar nada.
fn is_path_safe(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[cfg(test)]
mod tests {
    use secrecy::ExposeSecret;
    use serde_json::json;
    use shibals_core::ports::PairingApi;
    use shibals_domain::pairing::PairingPoll;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::{PairingClient, StartResponse, ticket_from};
    use crate::server_url::ServerEndpoint;

    /// Un server de mentira que atiende un solo pedido: devuelve lo que llegó y contesta esto.
    async fn serve_once(
        response: &'static str,
    ) -> (ServerEndpoint, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut received = Vec::new();
            let mut buffer = [0_u8; 4096];
            loop {
                let read = socket.read(&mut buffer).await.unwrap();
                received.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&received);
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let expected = head
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .and_then(|value| value.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if body.len() >= expected {
                        break;
                    }
                }
            }
            socket.write_all(response.as_bytes()).await.unwrap();
            String::from_utf8(received).unwrap()
        });
        let endpoint = ServerEndpoint::parse(&format!("http://127.0.0.1:{port}")).unwrap();
        (endpoint, handle)
    }

    fn response_with(status: &str, body: &str) -> &'static str {
        Box::leak(
            format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .into_boxed_str(),
        )
    }

    #[tokio::test]
    async fn pide_un_codigo_con_el_nombre_de_la_pc() {
        let created = response_with(
            "201 Created",
            r#"{"pairingId":"p1","userCode":"K7Q-4MZ","pollSecret":"s3cr3t","expiresAt":"2026-11-25T18:00:00.000Z","interval":3,"verificationUrl":"http://localhost:5190/vincular?code=K7Q-4MZ"}"#,
        );
        let (endpoint, received) = serve_once(created).await;
        let mut client = PairingClient::new(endpoint).unwrap();

        let ticket = client.start("PC-DE-JUAN").await.unwrap();

        assert_eq!(ticket.user_code, "K7Q-4MZ");
        assert_eq!(ticket.pairing_id, "p1");
        assert_eq!(ticket.poll_secret.expose_secret(), "s3cr3t");
        assert_eq!(ticket.interval.as_secs(), 3);
        assert_eq!(
            ticket.verification_url,
            "http://localhost:5190/vincular?code=K7Q-4MZ"
        );
        let request = received.await.unwrap();
        assert!(request.starts_with("POST /api/agent/pairings HTTP/1.1\r\n"));
        assert!(request.ends_with(r#"{"deviceName":"PC-DE-JUAN"}"#));
        assert!(request.to_ascii_lowercase().contains("host: 127.0.0.1:"));
        assert!(!request.to_ascii_lowercase().contains("authorization"));
    }

    #[tokio::test]
    async fn consulta_con_el_poll_secret_como_bearer() {
        let (endpoint, received) =
            serve_once(response_with("200 OK", r#"{"status":"pending"}"#)).await;
        let mut client = PairingClient::new(endpoint).unwrap();
        let ticket = ticket_from(start_response()).unwrap();

        let poll = client.poll(&ticket).await.unwrap();

        assert!(matches!(poll, PairingPoll::Pending));
        let request = received.await.unwrap();
        assert!(request.starts_with("GET /api/agent/pairings/p1 HTTP/1.1\r\n"));
        assert!(request.contains("authorization: Bearer s3cr3t"));
    }

    #[tokio::test]
    async fn al_confirmar_devuelve_el_token_de_la_pc() {
        let body = json!({ "status": "confirmed", "deviceToken": "tok-abc_123" }).to_string();
        let (endpoint, _received) = serve_once(response_with("200 OK", &body)).await;
        let mut client = PairingClient::new(endpoint).unwrap();
        let ticket = ticket_from(start_response()).unwrap();

        let poll = client.poll(&ticket).await.unwrap();

        let PairingPoll::Confirmed(token) = poll else {
            panic!("tenía que estar confirmada");
        };
        assert_eq!(token.expose(), "tok-abc_123");
    }

    #[tokio::test]
    async fn un_404_es_que_la_vinculacion_ya_no_existe() {
        let (endpoint, _received) =
            serve_once(response_with("404 Not Found", r#"{"message":"x"}"#)).await;
        let mut client = PairingClient::new(endpoint).unwrap();
        let ticket = ticket_from(start_response()).unwrap();

        assert!(matches!(
            client.poll(&ticket).await.unwrap(),
            PairingPoll::Gone
        ));
    }

    #[tokio::test]
    async fn un_token_con_caracteres_invalidos_no_se_acepta() {
        let body = json!({ "status": "confirmed", "deviceToken": "con espacio" }).to_string();
        let (endpoint, _received) = serve_once(response_with("200 OK", &body)).await;
        let mut client = PairingClient::new(endpoint).unwrap();
        let ticket = ticket_from(start_response()).unwrap();

        assert!(client.poll(&ticket).await.is_err());
    }

    fn start_response() -> StartResponse {
        serde_json::from_value(json!({
            "pairingId": "p1",
            "userCode": "K7Q-4MZ",
            "pollSecret": "s3cr3t",
            "interval": 3,
            "verificationUrl": "http://localhost:5190/vincular?code=K7Q-4MZ",
        }))
        .unwrap()
    }

    #[test]
    fn rechaza_una_pagina_que_no_es_http() {
        for url in [
            "javascript:alert(1)",
            "file:///c:/windows/system32/calc.exe",
            "calc.exe",
        ] {
            let mut response = start_response();
            response.verification_url = url.to_owned();

            assert!(ticket_from(response).is_err(), "{url}");
        }
    }

    #[test]
    fn rechaza_un_identificador_que_rompe_la_ruta() {
        let mut response = start_response();
        response.pairing_id = "../devices".to_owned();

        assert!(ticket_from(response).is_err());
    }

    #[test]
    fn un_intervalo_absurdo_se_cambia_por_el_normal() {
        for interval in [0, 3_600] {
            let mut response = start_response();
            response.interval = interval;

            assert_eq!(ticket_from(response).unwrap().interval.as_secs(), 3);
        }
    }
}
