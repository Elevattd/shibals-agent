//! Reloj de mentira con tiempo virtual: `sleep` avanza la hora sin esperar de verdad, así los
//! tests de plazos de minutos corren al instante.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use crate::ports::Clock;

/// Reloj que avanza solo cuando alguien duerme.
#[derive(Debug)]
pub struct ManualClock {
    now: Cell<Instant>,
    /// Las esperas pedidas, en orden.
    pub sleeps: RefCell<Vec<Duration>>,
}

impl Default for ManualClock {
    fn default() -> Self {
        Self {
            now: Cell::new(Instant::now()),
            sleeps: RefCell::new(Vec::new()),
        }
    }
}

#[expect(
    clippy::unused_async_trait_impl,
    reason = "doble de test síncrono que cumple un trait async"
)]
impl Clock for ManualClock {
    async fn sleep(&self, duration: Duration) {
        self.sleeps.borrow_mut().push(duration);
        if let Some(later) = self.now.get().checked_add(duration) {
            self.now.set(later);
        }
    }

    fn now(&self) -> Instant {
        self.now.get()
    }
}
