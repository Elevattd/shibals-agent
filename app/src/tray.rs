//! Ícono de bandeja: gris sin cliente, verde atento, verde oscuro dormido. Menú con
//! "Vinculación", "Diagnóstico", "Arrancar con Windows" y "Salir". El texto dice
//! también el estado de la vinculación y si auto-aceptar está activo.

use tauri::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager};

use shibals_core::link_supervisor::LinkStatus;
use shibals_domain::agent_settings::AutoAcceptSetting;
use shibals_domain::game_phase::AgentMode;

use crate::link_view::LinkState;
use crate::status_view::AgentState;
use crate::{diagnostics_window, pairing_window, tray_icon};

/// Id del ícono de bandeja.
const TRAY_ID: &str = "shibals";
/// Id del ítem que abre la ventana de vinculación.
const MENU_PAIRING: &str = "pairing";
/// Id del ítem que abre la ventana de diagnóstico.
const MENU_DIAGNOSTICS: &str = "diagnostics";
/// Id del ítem que prende y apaga el arranque con Windows.
const MENU_AUTOSTART: &str = "autostart";
/// Id del ítem que cierra el agente.
const MENU_QUIT: &str = "quit";

/// El ítem "Arrancar con Windows", para marcarlo según lo que quedó en el registro.
struct AutostartItem(CheckMenuItem<tauri::Wry>);

/// Crea el ícono de bandeja en gris (esperando el cliente).
///
/// # Errors
///
/// [`tauri::Error`] si Windows no deja crear el ícono o el menú.
pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let pairing = MenuItem::with_id(app, MENU_PAIRING, "Vinculación", true, None::<&str>)?;
    let diagnostics = MenuItem::with_id(app, MENU_DIAGNOSTICS, "Diagnóstico", true, None::<&str>)?;
    let autostart = CheckMenuItem::with_id(
        app,
        MENU_AUTOSTART,
        "Arrancar con Windows",
        true,
        autostart_enabled(),
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, MENU_QUIT, "Salir", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&pairing, &diagnostics, &autostart, &quit])?;
    app.manage(AutostartItem(autostart));
    TrayIconBuilder::with_id(TRAY_ID)
        .icon(tray_icon::image(AgentMode::Waiting))
        .tooltip(tooltip(
            AgentMode::Waiting,
            AutoAcceptSetting::Off,
            None,
            "",
        ))
        .menu(&menu)
        .on_menu_event(on_menu_event)
        .build(app)?;
    Ok(())
}

/// Vuelve a dibujar el ícono y su texto con el último estado del agente y de la vinculación.
pub fn refresh(app: &AppHandle) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let agent = app.state::<AgentState>().0.borrow().clone();
    let mode = agent.mode;
    let link = app.state::<LinkState>();
    let text = tooltip(
        mode,
        agent.auto_accept,
        link.status.borrow().as_ref(),
        &link.device_name,
    );
    if let Err(error) = tray.set_icon(Some(tray_icon::image(mode))) {
        tracing::warn!(%error, "no se pudo cambiar el ícono de bandeja");
    }
    if let Err(error) = tray.set_tooltip(Some(text)) {
        tracing::warn!(%error, "no se pudo cambiar el texto de la bandeja");
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "la firma del callback de menú la impone Tauri"
)]
fn on_menu_event(app: &AppHandle, event: MenuEvent) {
    match event.id().as_ref() {
        MENU_PAIRING => pairing_window::open(app),
        MENU_DIAGNOSTICS => diagnostics_window::open(app),
        MENU_AUTOSTART => toggle_autostart(app),
        MENU_QUIT => app.exit(0),
        _ => {}
    }
}

/// Si el arranque con Windows está activado. Si no se puede leer, se muestra apagado.
fn autostart_enabled() -> bool {
    shibals_win::autostart::is_enabled()
        .inspect_err(|error| tracing::warn!(%error, "no se pudo leer el arranque con Windows"))
        .unwrap_or(false)
}

/// Prende o apaga el arranque con Windows y deja la marca del menú como quedó en el registro.
fn toggle_autostart(app: &AppHandle) {
    let changed = if autostart_enabled() {
        shibals_win::autostart::disable()
    } else {
        std::env::current_exe()
            .map_err(|error| tracing::warn!(%error, "no se sabe dónde está el agente"))
            .map_or(Ok(()), |exe| shibals_win::autostart::enable(&exe))
    };
    if let Err(error) = changed {
        tracing::warn!(%error, "no se pudo cambiar el arranque con Windows");
    }
    let enabled = autostart_enabled();
    tracing::info!(enabled, "arranque con Windows");
    if let Err(error) = app.state::<AutostartItem>().0.set_checked(enabled) {
        tracing::warn!(%error, "no se pudo marcar el menú");
    }
}

/// El texto de la bandeja: el modo del agente, el estado de la vinculación y si auto-aceptar
/// está activo (Windows corta a 127 caracteres; el nombre de la PC tiene como mucho 40).
fn tooltip(
    mode: AgentMode,
    auto_accept: AutoAcceptSetting,
    link: Option<&LinkStatus>,
    device_name: &str,
) -> String {
    let client = match mode {
        AgentMode::Waiting => "esperando el cliente de LoL",
        AgentMode::Attentive => "conectado al cliente de LoL",
        AgentMode::Asleep => "en partida (dormido)",
    };
    let auto_accept = match auto_accept {
        AutoAcceptSetting::On => " · auto-aceptar activo",
        AutoAcceptSetting::Off => "",
    };
    link_line(link, device_name).map_or_else(
        || format!("Shibals: {client}{auto_accept}"),
        |state| format!("Shibals: {client} · {state}{auto_accept}"),
    )
}

fn link_line(link: Option<&LinkStatus>, device_name: &str) -> Option<String> {
    match link? {
        LinkStatus::RequestingCode => Some("vinculando…".to_owned()),
        LinkStatus::WaitingConfirmation { user_code, .. } => {
            Some(format!("confirmá el código {user_code} en la web"))
        }
        LinkStatus::Connecting => Some("conectando con el server".to_owned()),
        LinkStatus::Connected => Some(format!("Vinculada a {device_name}")),
        LinkStatus::Disconnected => Some("sin conexión con el server".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use shibals_core::link_supervisor::LinkStatus;
    use shibals_domain::agent_settings::AutoAcceptSetting;
    use shibals_domain::game_phase::AgentMode;

    use super::tooltip;

    const OFF: AutoAcceptSetting = AutoAcceptSetting::Off;

    #[test]
    fn conectada_dice_a_que_pc_esta_vinculada() {
        assert_eq!(
            tooltip(
                AgentMode::Attentive,
                OFF,
                Some(&LinkStatus::Connected),
                "PC-DE-JUAN"
            ),
            "Shibals: conectado al cliente de LoL · Vinculada a PC-DE-JUAN"
        );
    }

    #[test]
    fn esperando_la_confirmacion_dice_el_codigo() {
        let status = LinkStatus::WaitingConfirmation {
            user_code: "K7Q-4MZ".to_owned(),
            verification_url: "https://x.example".to_owned(),
        };

        assert_eq!(
            tooltip(AgentMode::Waiting, OFF, Some(&status), "PC"),
            "Shibals: esperando el cliente de LoL · confirmá el código K7Q-4MZ en la web"
        );
    }

    #[test]
    fn sin_canal_solo_dice_el_modo() {
        assert_eq!(
            tooltip(AgentMode::Asleep, OFF, None, "PC"),
            "Shibals: en partida (dormido)"
        );
    }

    #[test]
    fn el_texto_mas_largo_entra_en_los_127_caracteres_de_windows() {
        let name = "N".repeat(40);

        let text = tooltip(
            AgentMode::Attentive,
            AutoAcceptSetting::On,
            Some(&LinkStatus::Connected),
            &name,
        );

        assert!(text.chars().count() <= 127, "{}", text.chars().count());
    }

    #[test]
    fn con_auto_aceptar_activo_lo_dice() {
        assert_eq!(
            tooltip(
                AgentMode::Attentive,
                AutoAcceptSetting::On,
                Some(&LinkStatus::Connected),
                "PC"
            ),
            "Shibals: conectado al cliente de LoL · Vinculada a PC · auto-aceptar activo"
        );
    }
}
