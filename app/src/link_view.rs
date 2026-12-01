//! El estado de la vinculación y del canal como lo ve la ventana de vinculación, y los comandos
//! de Tauri que la sirven.

use serde::Serialize;
use shibals_core::link_supervisor::LinkStatus;
use tokio::sync::watch;

/// Evento de Tauri con cada cambio de la vinculación (lo escucha `ui/`).
pub const LINK_EVENT: &str = "link-status";

/// Estado para la `ui/`: `{ "state": "waiting-confirmation", "userCode": "K7Q-4MZ", ... }`. La
/// dirección de la web no viaja: el botón "Abrir en el navegador" la pide a Rust, que es quien
/// la tiene.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkView {
    /// `off`, `requesting-code`, `waiting-confirmation`, `connecting`, `connected` o
    /// `disconnected`.
    pub state: &'static str,
    /// El código para confirmar en la web; solo con `waiting-confirmation`.
    pub user_code: Option<String>,
    /// El nombre con que esta PC se presenta.
    pub device_name: String,
}

impl LinkView {
    /// La vista de este estado (`None`: el canal con el server no arrancó).
    #[must_use]
    pub fn of(status: Option<&LinkStatus>, device_name: &str) -> Self {
        let (state, user_code) = match status {
            None => ("off", None),
            Some(LinkStatus::RequestingCode) => ("requesting-code", None),
            Some(LinkStatus::WaitingConfirmation { user_code, .. }) => {
                ("waiting-confirmation", Some(user_code.clone()))
            }
            Some(LinkStatus::Connecting) => ("connecting", None),
            Some(LinkStatus::Connected) => ("connected", None),
            Some(LinkStatus::Disconnected) => ("disconnected", None),
        };
        Self {
            state,
            user_code,
            device_name: device_name.to_owned(),
        }
    }
}

/// El último estado de la vinculación, para quien lo pida (la ventana, al abrirse).
pub struct LinkState {
    /// El estado actual (`None` si el canal no arrancó).
    pub status: watch::Receiver<Option<LinkStatus>>,
    /// El nombre de esta PC.
    pub device_name: String,
}

/// Comando `link_status`: el estado actual de la vinculación.
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri entrega el `State` por valor"
)]
pub fn link_status(state: tauri::State<'_, LinkState>) -> LinkView {
    LinkView::of(state.status.borrow().as_ref(), &state.device_name)
}

/// Comando `open_pairing_page`: abre en el navegador la página donde se confirma el código. La
/// dirección sale del estado de Rust, nunca de la ventana.
///
/// # Errors
///
/// Un texto en castellano si no hay un código esperando o no se pudo abrir.
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri entrega el `State` por valor"
)]
pub fn open_pairing_page(state: tauri::State<'_, LinkState>) -> Result<(), &'static str> {
    let url = match state.status.borrow().as_ref() {
        Some(LinkStatus::WaitingConfirmation {
            verification_url, ..
        }) => verification_url.clone(),
        _ => return Err("No hay un código para confirmar."),
    };
    shibals_win::open_url::open_url(&url).map_err(|error| {
        tracing::warn!(%error, "no se pudo abrir la página de vinculación");
        "No se pudo abrir el navegador."
    })
}

#[cfg(test)]
mod tests {
    use shibals_core::link_supervisor::LinkStatus;

    use super::LinkView;

    #[test]
    fn sin_canal_el_estado_es_off() {
        let view = LinkView::of(None, "PC-DE-JUAN");

        assert_eq!(view.state, "off");
        assert_eq!(view.device_name, "PC-DE-JUAN");
    }

    #[test]
    fn esperando_la_confirmacion_lleva_el_codigo_pero_no_la_direccion() {
        let status = LinkStatus::WaitingConfirmation {
            user_code: "K7Q-4MZ".to_owned(),
            verification_url: "https://x.example/vincular?code=K7Q-4MZ".to_owned(),
        };

        let view = LinkView::of(Some(&status), "PC");

        assert_eq!(view.state, "waiting-confirmation");
        assert_eq!(view.user_code.as_deref(), Some("K7Q-4MZ"));
        let json = serde_json::to_string(&view).unwrap();
        assert!(!json.contains("https://"));
        assert!(json.contains("userCode"));
    }

    #[test]
    fn cada_estado_tiene_su_nombre() {
        for (status, name) in [
            (LinkStatus::RequestingCode, "requesting-code"),
            (LinkStatus::Connecting, "connecting"),
            (LinkStatus::Connected, "connected"),
            (LinkStatus::Disconnected, "disconnected"),
        ] {
            assert_eq!(LinkView::of(Some(&status), "PC").state, name);
        }
    }
}
