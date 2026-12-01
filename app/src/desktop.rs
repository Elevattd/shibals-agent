//! El escritorio del usuario: abrir el navegador y saber si hay una ventana del agente abierta.

use shibals_core::ports::{Desktop, DesktopError};
use tauri::{AppHandle, Manager};

/// [`Desktop`] sobre Tauri y Windows.
pub struct AppDesktop {
    app: AppHandle,
}

impl AppDesktop {
    /// Para esta app.
    pub const fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl Desktop for AppDesktop {
    fn open_url(&self, url: &str) -> Result<(), DesktopError> {
        shibals_win::open_url::open_url(url).map_err(|error| {
            tracing::warn!(%error, "no se pudo abrir el navegador");
            DesktopError
        })
    }

    fn window_is_open(&self) -> bool {
        !self.app.webview_windows().is_empty()
    }
}
