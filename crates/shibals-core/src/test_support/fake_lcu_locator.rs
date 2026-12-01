//! Vigilante del `lockfile` falso: entrega los cambios que el test preparó y después termina.

use std::collections::VecDeque;

use crate::ports::{LcuLocator, LocatorEvent};

/// Vigilante en memoria.
#[derive(Debug)]
pub struct FakeLcuLocator {
    changes: VecDeque<LocatorEvent>,
}

impl FakeLcuLocator {
    /// Entrega estos cambios, en orden, y después `None`.
    pub fn with(changes: Vec<LocatorEvent>) -> Self {
        Self {
            changes: changes.into(),
        }
    }
}

#[expect(
    clippy::unused_async_trait_impl,
    reason = "doble de test síncrono que cumple un trait async"
)]
impl LcuLocator for FakeLcuLocator {
    async fn next_change(&mut self) -> Option<LocatorEvent> {
        self.changes.pop_front()
    }
}
