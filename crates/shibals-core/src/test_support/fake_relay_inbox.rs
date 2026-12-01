//! Lo que el canal le pasa al vigilante del LCU, preparado por el test.

use std::collections::VecDeque;
use std::future::pending;

use shibals_domain::agent_command::CommandReply;

use crate::ports::{RelayInbox, RelayRequest};

/// Entrega los pedidos preparados y anota las respuestas. Sin pedidos, espera para siempre.
#[derive(Debug, Default)]
pub struct FakeRelayInbox {
    /// Lo que va a llegar, en orden.
    pub requests: VecDeque<RelayRequest>,
    /// Las respuestas devueltas, en orden.
    pub replies: Vec<CommandReply>,
}

impl FakeRelayInbox {
    /// Con estos pedidos.
    pub fn with(requests: Vec<RelayRequest>) -> Self {
        Self {
            requests: requests.into(),
            replies: Vec::new(),
        }
    }
}

impl RelayInbox for FakeRelayInbox {
    async fn next_request(&mut self) -> RelayRequest {
        match self.requests.pop_front() {
            Some(request) => request,
            None => pending().await,
        }
    }

    fn reply(&mut self, reply: CommandReply) {
        self.replies.push(reply);
    }
}
