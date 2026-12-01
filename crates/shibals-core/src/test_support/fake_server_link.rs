//! Canal con el server falso: anota lo que se manda y entrega lo que el test preparó.

use std::collections::VecDeque;
use std::future::pending;

use shibals_domain::device_token::DeviceToken;
use shibals_domain::link_messages::{AgentMessage, ServerMessage};

use crate::ports::{LinkError, ServerLink};

/// Cualquier cosa que le pasó al canal, en orden.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkCall {
    /// `connect` con este token.
    Connect(String),
    /// `disconnect`.
    Disconnect,
    /// `ping`.
    Ping,
    /// `send` de este mensaje.
    Send(AgentMessage),
}

/// Canal en memoria. Sin resultados preparados, conectar anda; sin mensajes preparados,
/// `next_message` espera para siempre.
#[derive(Debug, Default)]
pub struct FakeServerLink {
    /// Qué contesta cada `connect`, en orden.
    pub connect_results: VecDeque<Result<(), LinkError>>,
    /// Lo que llega del server, en orden.
    pub incoming: VecDeque<Result<ServerMessage, LinkError>>,
    /// Después de este número de pings, `ping` falla con `Disconnected` (corta la sesión).
    pub fail_ping_after: Option<usize>,
    /// Todo lo que pasó.
    pub calls: Vec<LinkCall>,
}

impl FakeServerLink {
    /// Los mensajes mandados, sin el resto de las llamadas.
    pub fn sent(&self) -> Vec<AgentMessage> {
        self.calls
            .iter()
            .filter_map(|call| match call {
                LinkCall::Send(message) => Some(message.clone()),
                _ => None,
            })
            .collect()
    }

    /// Cuántos pings se mandaron.
    pub fn pings(&self) -> usize {
        self.calls
            .iter()
            .filter(|call| **call == LinkCall::Ping)
            .count()
    }

    /// Cuántas veces se intentó conectar.
    pub fn connects(&self) -> usize {
        self.calls
            .iter()
            .filter(|call| matches!(call, LinkCall::Connect(_)))
            .count()
    }
}

#[expect(
    clippy::unused_async_trait_impl,
    reason = "doble de test síncrono que cumple un trait async"
)]
impl ServerLink for FakeServerLink {
    async fn connect(&mut self, token: &DeviceToken) -> Result<(), LinkError> {
        self.calls
            .push(LinkCall::Connect(token.expose().to_owned()));
        self.connect_results.pop_front().unwrap_or(Ok(()))
    }

    fn disconnect(&mut self) {
        self.calls.push(LinkCall::Disconnect);
    }

    async fn send(&mut self, message: &AgentMessage) -> Result<(), LinkError> {
        self.calls.push(LinkCall::Send(message.clone()));
        Ok(())
    }

    async fn ping(&mut self) -> Result<(), LinkError> {
        let before = self.pings();
        self.calls.push(LinkCall::Ping);
        match self.fail_ping_after {
            Some(limit) if before >= limit => Err(LinkError::Disconnected),
            _ => Ok(()),
        }
    }

    async fn next_message(&mut self) -> Result<ServerMessage, LinkError> {
        if let Some(next) = self.incoming.pop_front() {
            return next;
        }
        pending().await
    }
}
