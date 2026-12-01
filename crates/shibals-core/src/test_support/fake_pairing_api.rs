//! HTTP de la vinculación falso: contesta lo que el test preparó.

use std::collections::VecDeque;
use std::time::Duration;

use secrecy::SecretString;
use shibals_domain::pairing::{PairingPoll, PairingTicket};

use crate::ports::{PairingApi, PairingError};

/// Un código de ejemplo, con el intervalo de 3 s del server.
pub fn ticket(user_code: &str) -> PairingTicket {
    PairingTicket {
        pairing_id: "pairing-1".to_owned(),
        user_code: user_code.to_owned(),
        poll_secret: SecretString::from("poll-secret".to_owned()),
        interval: Duration::from_secs(3),
        verification_url: format!("http://web.test/vincular?code={user_code}"),
    }
}

/// Vinculación en memoria. Sin respuestas preparadas, consultar da `Pending` y pedir un código
/// falla.
#[derive(Debug, Default)]
pub struct FakePairingApi {
    /// Qué contesta cada pedido de código, en orden.
    pub tickets: VecDeque<Result<PairingTicket, PairingError>>,
    /// Qué contesta cada consulta, en orden.
    pub polls: VecDeque<Result<PairingPoll, PairingError>>,
    /// Los nombres de PC con los que se pidió un código.
    pub started_with: Vec<String>,
}

#[expect(
    clippy::unused_async_trait_impl,
    reason = "doble de test síncrono que cumple un trait async"
)]
impl PairingApi for FakePairingApi {
    async fn start(&mut self, device_name: &str) -> Result<PairingTicket, PairingError> {
        self.started_with.push(device_name.to_owned());
        self.tickets
            .pop_front()
            .unwrap_or(Err(PairingError::Unreachable))
    }

    async fn poll(&mut self, _ticket: &PairingTicket) -> Result<PairingPoll, PairingError> {
        self.polls.pop_front().unwrap_or(Ok(PairingPoll::Pending))
    }
}
