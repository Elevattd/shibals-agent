//! Escritorio falso: anota las páginas que se abrieron.

use std::cell::{Cell, RefCell};

use crate::ports::{Desktop, DesktopError};

/// Escritorio en memoria.
#[derive(Debug, Default)]
pub struct FakeDesktop {
    /// Las URLs que se pidió abrir, en orden.
    pub opened: RefCell<Vec<String>>,
    /// Si abrir el navegador falla.
    pub open_fails: Cell<bool>,
    /// Si hay una ventana abierta.
    pub window_open: Cell<bool>,
}

impl Desktop for FakeDesktop {
    fn open_url(&self, url: &str) -> Result<(), DesktopError> {
        self.opened.borrow_mut().push(url.to_owned());
        if self.open_fails.get() {
            return Err(DesktopError);
        }
        Ok(())
    }

    fn window_is_open(&self) -> bool {
        self.window_open.get()
    }
}
