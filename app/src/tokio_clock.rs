//! El reloj real, sobre `tokio::time`.

use std::time::{Duration, Instant};

use shibals_core::ports::Clock;

/// Reloj de `tokio` (el timer del runtime `current_thread`; no crea hilos).
#[derive(Debug, Default, Clone, Copy)]
pub struct TokioClock;

impl Clock for TokioClock {
    async fn sleep(&self, duration: Duration) {
        tokio::time::sleep(duration).await;
    }

    fn now(&self) -> Instant {
        Instant::now()
    }
}
