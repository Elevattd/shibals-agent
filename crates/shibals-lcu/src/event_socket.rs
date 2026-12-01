//! WebSocket de eventos del LCU (`wss://127.0.0.1:<puerto>/`): suscribir, desuscribir y leer.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use hyper::header::{AUTHORIZATION, HeaderValue};
use rustls::ClientConfig;
use shibals_domain::lcu_event::{LcuEvent, LcuTopic};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

use crate::error::LcuAdapterError;
use crate::{riot_tls, wall_clock, wamp};

/// Tope de un mensaje del LCU. La sesión de la champ select, el evento
/// más grande que se usa, ronda las decenas de KB.
const MAX_MESSAGE_BYTES: usize = 1_048_576;

/// Tope para conectar y hacer el handshake.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);

/// El WebSocket abierto con el LCU.
pub struct EventSocket {
    stream: WebSocketStream<TlsStream<TcpStream>>,
}

impl EventSocket {
    /// Conecta y hace el handshake con este `Authorization`.
    ///
    /// # Errors
    ///
    /// [`LcuAdapterError`] si no se pudo conectar, el certificado no es de Riot o el LCU
    /// rechazó la clave.
    pub async fn open(
        port: u16,
        authorization: &HeaderValue,
        tls: Arc<ClientConfig>,
    ) -> Result<Self, LcuAdapterError> {
        timeout(HANDSHAKE_TIMEOUT, Self::handshake(port, authorization, tls))
            .await
            .map_err(|_| LcuAdapterError::Timeout)?
    }

    async fn handshake(
        port: u16,
        authorization: &HeaderValue,
        tls: Arc<ClientConfig>,
    ) -> Result<Self, LcuAdapterError> {
        let mut request = format!("wss://127.0.0.1:{port}/").into_client_request()?;
        request
            .headers_mut()
            .insert(AUTHORIZATION, authorization.clone());
        let stream = riot_tls::connect(port, tls).await?;
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_MESSAGE_BYTES))
            .max_frame_size(Some(MAX_MESSAGE_BYTES));
        let (stream, _response) =
            tokio_tungstenite::client_async_with_config(request, stream, Some(config)).await?;
        Ok(Self { stream })
    }

    /// Se suscribe a un tema.
    ///
    /// # Errors
    ///
    /// [`LcuAdapterError::WebSocket`] si no se pudo mandar.
    pub async fn subscribe(&mut self, topic: LcuTopic) -> Result<(), LcuAdapterError> {
        self.send(wamp::subscribe_message(topic)).await
    }

    /// Se desuscribe de un tema.
    ///
    /// # Errors
    ///
    /// [`LcuAdapterError::WebSocket`] si no se pudo mandar.
    pub async fn unsubscribe(&mut self, topic: LcuTopic) -> Result<(), LcuAdapterError> {
        self.send(wamp::unsubscribe_message(topic)).await
    }

    /// Espera el próximo evento que interese. Los mensajes que no son eventos (o son de temas
    /// que no interesan) se descartan; los pings los contesta `tungstenite`.
    ///
    /// # Errors
    ///
    /// [`LcuAdapterError::Closed`] o [`LcuAdapterError::WebSocket`] si se cortó.
    pub async fn next_event(&mut self) -> Result<LcuEvent, LcuAdapterError> {
        loop {
            let message = self.stream.next().await.ok_or(LcuAdapterError::Closed)??;
            match message {
                Message::Text(text) => {
                    match wamp::decode_event(text.as_str(), wall_clock::now_epoch_ms()) {
                        Ok(Some(event)) => return Ok(event),
                        Ok(None) => {}
                        Err(error) => tracing::debug!(%error, "mensaje del LCU ignorado"),
                    }
                }
                Message::Close(_) => return Err(LcuAdapterError::Closed),
                Message::Binary(_) | Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => {}
            }
        }
    }

    async fn send(&mut self, text: String) -> Result<(), LcuAdapterError> {
        self.stream.send(Message::text(text)).await?;
        Ok(())
    }
}
