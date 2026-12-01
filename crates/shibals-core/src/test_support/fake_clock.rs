//! Reloj falso: anota las esperas y vuelve enseguida.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use crate::ports::Clock;

/// Reloj que no espera de verdad.
#[derive(Debug, Default)]
pub struct FakeClock {
    /// Las esperas pedidas, en orden.
    pub sleeps: RefCell<Vec<Duration>>,
}

impl Clock for FakeClock {
    async fn sleep(&self, duration: Duration) {
        self.sleeps.borrow_mut().push(duration);
    }

    fn now(&self) -> Instant {
        Instant::now()
    }
}
