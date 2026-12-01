//! Control de energía falso: cuenta los recortes de memoria.

use std::cell::Cell;

use crate::ports::PowerControl;

/// Control de energía en memoria.
#[derive(Debug, Default)]
pub struct FakePowerControl {
    /// Cuántas veces se pidió recortar la memoria.
    pub trims: Cell<usize>,
}

impl PowerControl for FakePowerControl {
    fn trim_memory(&self) {
        self.trims.set(self.trims.get().saturating_add(1));
    }
}
