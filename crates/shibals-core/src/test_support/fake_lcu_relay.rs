//! Relay hacia el vigilante del LCU falso: anota lo que le pasa el canal y contesta cada comando
//! con lo que el test preparó.

use std::collections::VecDeque;
use std::future::pending;

use shibals_domain::agent_command::{CommandError, CommandReply, CommandRequest};
use shibals_domain::agent_settings::AutoAcceptSetting;

use crate::ports::LcuRelay;

/// Relay en memoria. Cada comando encolado se contesta enseguida con `answer`.
#[derive(Debug)]
pub struct FakeLcuRelay {
    /// Los comandos encolados, en orden.
    pub submitted: Vec<CommandRequest>,
    /// Las configuraciones pasadas, en orden.
    pub settings: Vec<AutoAcceptSetting>,
    /// Con qué contesta el "vigilante" cada comando.
    pub answer: Result<(), CommandError>,
    /// Si la cola está llena (`submit` falla con `Busy`).
    pub full: bool,
    replies: VecDeque<CommandReply>,
}

impl Default for FakeLcuRelay {
    fn default() -> Self {
        Self {
            submitted: Vec::new(),
            settings: Vec::new(),
            answer: Ok(()),
            full: false,
            replies: VecDeque::new(),
        }
    }
}

impl LcuRelay for FakeLcuRelay {
    fn submit(&mut self, request: CommandRequest) -> Result<(), CommandError> {
        if self.full {
            return Err(CommandError::Busy);
        }
        self.replies.push_back(CommandReply {
            command_id: request.command_id.clone(),
            result: self.answer,
        });
        self.submitted.push(request);
        Ok(())
    }

    fn configure(&mut self, setting: AutoAcceptSetting) {
        self.settings.push(setting);
    }

    async fn next_reply(&mut self) -> CommandReply {
        match self.replies.pop_front() {
            Some(reply) => reply,
            None => pending().await,
        }
    }
}
