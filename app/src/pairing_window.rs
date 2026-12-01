//! La ventana de vinculación: muestra el código grande y el botón para abrir la web. Se crea al
//! pedirla y se destruye al cerrarla, así el WebView2 solo vive mientras está abierta.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

/// Etiqueta de la ventana (la usa `capabilities/default.json` y la `ui/` para saber qué
/// mostrar).
const LABEL: &str = "pairing";
/// Página de la `ui/`.
const PAGE: &str = "index.html";
/// Título de la ventana.
const TITLE: &str = "Shibals — vincular esta PC";
/// Ancho en píxeles lógicos.
const WIDTH: f64 = 380.0;
/// Alto en píxeles lógicos.
const HEIGHT: f64 = 320.0;

/// Abre la ventana, o la trae al frente si ya está abierta.
pub fn open(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        if let Err(error) = window.set_focus() {
            tracing::warn!(%error, "no se pudo traer al frente la ventana de vinculación");
        }
        return;
    }
    let built = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(PAGE.into()))
        .title(TITLE)
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .build();
    if let Err(error) = built {
        tracing::warn!(%error, "no se pudo abrir la ventana de vinculación");
    }
}
