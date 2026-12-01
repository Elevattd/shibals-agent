//! El WebSocket saliente con el server (`wss://<host>/api/agent/ws`).
//!
//! Una conexión a la vez, con `Authorization: Bearer <deviceToken>` en el upgrade. Tope de 64 kB
//! por mensaje. La reconexión con espera creciente la decide el caso de uso
//! (`shibals_core::link_supervisor`); acá solo se abre, se manda, se lee y se cierra.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use rustls::ClientConfig;
use shibals_core::ports::{LinkError, ServerLink};
use shibals_domain::device_token::DeviceToken;
use shibals_domain::link_messages::{AgentMessage, MAX_MESSAGE_BYTES, ServerMessage};
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Bytes, Message};

use crate::bearer_auth::bearer_authorization;
use crate::error::LinkAdapterError;
use crate::server_url::ServerEndpoint;
use crate::transport::{self, Stream};

/// Ruta del WebSocket del agente.
pub const AGENT_WS_PATH: &str = "/api/agent/ws";

/// Código de cierre del server: la PC se desvinculó.
const CLOSE_REVOKED: u16 = 4401;

/// Código de cierre del server: la misma PC abrió otra conexión.
const CLOSE_REPLACED: u16 = 4409;

/// Tope para conectar y hacer el handshake.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// El canal con el server.
pub struct WsLink {
    endpoint: ServerEndpoint,
    tls: Option<Arc<ClientConfig>>,
    stream: Option<WebSocketStream<Stream>>,
}

impl WsLink {
    /// Canal hacia este server, todavía sin conectar. Con `https` arma la configuración TLS.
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
        Ok(Self {
            endpoint,
            tls,
            stream: None,
        })
    }

    async fn open(&self, token: &DeviceToken) -> Result<WebSocketStream<Stream>, LinkAdapterError> {
        let mut request = self
            .endpoint
            .websocket_url(AGENT_WS_PATH)
            .into_client_request()?;
        request.headers_mut().insert(
            hyper::header::AUTHORIZATION,
            bearer_authorization(token.expose())?,
        );
        let stream = transport::connect(&self.endpoint, self.tls.as_ref()).await?;
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_MESSAGE_BYTES))
            .max_frame_size(Some(MAX_MESSAGE_BYTES));
        let (stream, _response) =
            tokio_tungstenite::client_async_with_config(request, stream, Some(config)).await?;
        Ok(stream)
    }

    async fn send_message(&mut self, message: Message) -> Result<(), LinkAdapterError> {
        let stream = self.stream.as_mut().ok_or(LinkAdapterError::NotConnected)?;
        stream.send(message).await?;
        Ok(())
    }

    async fn read_message(&mut self) -> Result<ServerMessage, LinkError> {
        let stream = self.stream.as_mut().ok_or(LinkError::Disconnected)?;
        loop {
            let message = match stream.next().await {
                Some(Ok(message)) => message,
                Some(Err(error)) => {
                    tracing::warn!(%error, "falló la lectura del WebSocket del server");
                    return Err(LinkError::Disconnected);
                }
                None => return Err(LinkError::Disconnected),
            };
            match message {
                Message::Text(text) => match ServerMessage::parse(text.as_bytes()) {
                    Ok(message) => return Ok(message),
                    // Puede ser de un server más nuevo: se descarta y se anota solo el motivo.
                    Err(error) => tracing::debug!(%error, "mensaje del server descartado"),
                },
                Message::Close(frame) => return Err(closed_with(frame.as_ref())),
                Message::Binary(_) => tracing::debug!("mensaje binario del server descartado"),
                Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
            }
        }
    }
}

/// Qué significa que el server cierre con este código.
fn closed_with(frame: Option<&CloseFrame>) -> LinkError {
    match frame.map(|frame| u16::from(frame.code)) {
        Some(CLOSE_REVOKED) => LinkError::Revoked,
        Some(CLOSE_REPLACED) => LinkError::Replaced,
        _ => LinkError::Disconnected,
    }
}

impl ServerLink for WsLink {
    async fn connect(&mut self, token: &DeviceToken) -> Result<(), LinkError> {
        self.disconnect();
        let opened = timeout(CONNECT_TIMEOUT, self.open(token))
            .await
            .map_err(|_| LinkAdapterError::Timeout)
            .and_then(|result| result);
        match opened {
            Ok(stream) => {
                self.stream = Some(stream);
                Ok(())
            }
            Err(error) => {
                tracing::warn!(%error, "no se pudo abrir el WebSocket con el server");
                Err(error.into())
            }
        }
    }

    fn disconnect(&mut self) {
        self.stream = None;
    }

    async fn send(&mut self, message: &AgentMessage) -> Result<(), LinkError> {
        let json = message.to_json().map_err(|error| {
            tracing::error!(%error, "un mensaje del agente no se pudo escribir");
            LinkError::Disconnected
        })?;
        self.send_message(Message::text(json))
            .await
            .map_err(|error| {
                tracing::warn!(%error, "no se pudo mandar un mensaje al server");
                LinkError::Disconnected
            })
    }

    async fn ping(&mut self) -> Result<(), LinkError> {
        self.send_message(Message::Ping(Bytes::new()))
            .await
            .map_err(|error| {
                tracing::warn!(%error, "no se pudo mandar el ping al server");
                LinkError::Disconnected
            })
    }

    async fn next_message(&mut self) -> Result<ServerMessage, LinkError> {
        self.read_message().await
    }
}

#[cfg(test)]
mod tests {
    use futures_util::{SinkExt, StreamExt};
    use shibals_core::ports::{LinkError, ServerLink};
    use shibals_domain::device_token::DeviceToken;
    use shibals_domain::game_state::GameState;
    use shibals_domain::link_messages::{AgentMessage, ServerMessage};
    use tokio::net::TcpListener;
    use tokio_tungstenite::tungstenite::Message;
    use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
    use tokio_tungstenite::tungstenite::protocol::CloseFrame;
    use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

    use super::WsLink;
    use crate::server_url::ServerEndpoint;

    fn token() -> DeviceToken {
        DeviceToken::new("tok-abc".to_owned()).unwrap()
    }

    async fn listener() -> (TcpListener, ServerEndpoint) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let endpoint = ServerEndpoint::parse(&format!("http://127.0.0.1:{port}")).unwrap();
        (listener, endpoint)
    }

    #[tokio::test]
    #[expect(
        clippy::result_large_err,
        reason = "la firma del callback la impone tungstenite"
    )]
    async fn conecta_con_el_bearer_manda_el_hello_y_recibe_un_comando() {
        let (listener, endpoint) = listener().await;
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut seen = Vec::new();
            let callback =
                |request: &Request, response: Response| -> Result<Response, ErrorResponse> {
                    seen.push((
                        request.uri().path().to_owned(),
                        request.headers()["authorization"]
                            .to_str()
                            .unwrap()
                            .to_owned(),
                    ));
                    Ok(response)
                };
            let mut socket = tokio_tungstenite::accept_hdr_async(socket, callback)
                .await
                .unwrap();
            let hello = socket.next().await.unwrap().unwrap();
            socket
                .send(Message::text(
                    r#"{"type":"command","commandId":"c1","command":{"type":"ping"}}"#,
                ))
                .await
                .unwrap();
            (seen, hello)
        });
        let mut link = WsLink::new(endpoint).unwrap();

        link.connect(&token()).await.unwrap();
        link.send(&AgentMessage::State(GameState::CLOSED))
            .await
            .unwrap();
        let message = link.next_message().await.unwrap();

        let ServerMessage::Command { command_id, .. } = message else {
            panic!("no es un comando");
        };
        assert_eq!(command_id, "c1");
        let (seen, first) = server.await.unwrap();
        assert_eq!(
            seen,
            vec![("/api/agent/ws".to_owned(), "Bearer tok-abc".to_owned())]
        );
        assert_eq!(
            first.into_text().unwrap().as_str(),
            r#"{"type":"state","clientState":"closed","phase":null}"#
        );
    }

    #[tokio::test]
    async fn un_401_en_el_upgrade_es_unauthorized() {
        let (listener, endpoint) = listener().await;
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buffer = [0_u8; 2048];
            let _ = tokio::io::AsyncReadExt::read(&mut socket, &mut buffer).await;
            tokio::io::AsyncWriteExt::write_all(
                &mut socket,
                b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            )
            .await
            .unwrap();
        });
        let mut link = WsLink::new(endpoint).unwrap();

        assert_eq!(link.connect(&token()).await, Err(LinkError::Unauthorized));
    }

    #[tokio::test]
    async fn sin_server_es_unreachable() {
        let (listener, endpoint) = listener().await;
        drop(listener);
        let mut link = WsLink::new(endpoint).unwrap();

        assert_eq!(link.connect(&token()).await, Err(LinkError::Unreachable));
    }

    #[tokio::test]
    async fn el_cierre_4401_es_revoked_y_el_4409_es_replaced() {
        for (code, expected) in [(4401_u16, LinkError::Revoked), (4409, LinkError::Replaced)] {
            let (listener, endpoint) = listener().await;
            tokio::spawn(async move {
                let (socket, _) = listener.accept().await.unwrap();
                let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
                socket
                    .close(Some(CloseFrame {
                        code: CloseCode::from(code),
                        reason: "x".into(),
                    }))
                    .await
                    .unwrap();
                let _ = socket.next().await;
            });
            let mut link = WsLink::new(endpoint).unwrap();
            link.connect(&token()).await.unwrap();

            assert_eq!(link.next_message().await.unwrap_err(), expected);
        }
    }

    #[tokio::test]
    async fn descarta_lo_que_no_entiende_y_sigue_con_el_proximo_mensaje() {
        let (listener, endpoint) = listener().await;
        tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
            socket
                .send(Message::text(r#"{"type":"lobby-invite","from":"x"}"#))
                .await
                .unwrap();
            socket.send(Message::text("no es json")).await.unwrap();
            socket
                .send(Message::text(
                    r#"{"type":"command","commandId":"c2","command":{"type":"ping"}}"#,
                ))
                .await
                .unwrap();
            let _ = socket.next().await;
        });
        let mut link = WsLink::new(endpoint).unwrap();
        link.connect(&token()).await.unwrap();

        let ServerMessage::Command { command_id, .. } = link.next_message().await.unwrap() else {
            panic!("no es un comando");
        };

        assert_eq!(command_id, "c2");
    }

    #[tokio::test]
    async fn un_mensaje_de_mas_de_64_kb_corta_la_conexion() {
        let (listener, endpoint) = listener().await;
        tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(socket).await.unwrap();
            socket
                .send(Message::text("x".repeat(70_000)))
                .await
                .unwrap();
            let _ = socket.next().await;
        });
        let mut link = WsLink::new(endpoint).unwrap();
        link.connect(&token()).await.unwrap();

        assert_eq!(
            link.next_message().await.unwrap_err(),
            LinkError::Disconnected
        );
    }

    #[tokio::test]
    async fn sin_conexion_mandar_falla_con_disconnected() {
        let (_listener, endpoint) = listener().await;
        let mut link = WsLink::new(endpoint).unwrap();

        assert_eq!(
            link.send(&AgentMessage::State(GameState::CLOSED)).await,
            Err(LinkError::Disconnected)
        );
        assert_eq!(link.ping().await, Err(LinkError::Disconnected));
    }
}
