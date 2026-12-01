//! El hilo del agente: encuentra el cliente, compone el caso de uso y publica cada cambio de
//! estado en la bandeja y en la ventana de diagnóstico.

use std::hash::{BuildHasher, RandomState};

use tauri::{AppHandle, Emitter};
use tokio::sync::watch;

use shibals_core::watch_client::{AgentStatus, WatchClient};
use shibals_lcu::lcu_adapter::LcuAdapter;
use shibals_lcu::lockfile_locator::LockfileLocator;
use shibals_win::working_set::WindowsPowerControl;

use crate::lcu_relay::ChannelInbox;
use crate::status_view::{STATUS_EVENT, StatusView};
use crate::tokio_clock::TokioClock;
use crate::{client_dir, tray};

/// Vigila el cliente de LoL. Corre hasta que el vigilante del `lockfile` deje de funcionar (no
/// debería pasar). Cada cambio de estado se publica también en `agent`, de donde lo toma el canal
/// con el server; el emisor es de quien llama, así que sigue vivo aunque esta función termine.
/// Por `inbox` le llegan del canal los comandos y la configuración de la cuenta.
pub async fn run(
    app: AppHandle,
    status: watch::Sender<StatusView>,
    agent: &watch::Sender<AgentStatus>,
    mut inbox: ChannelInbox,
) {
    let install_dir = client_dir::locate().await;
    let mut locator = match LockfileLocator::watch(&install_dir) {
        Ok(locator) => locator,
        Err(error) => {
            tracing::error!(%error, "no se pudo vigilar la carpeta de LoL");
            return;
        }
    };
    let lcu = match LcuAdapter::new() {
        Ok(lcu) => lcu,
        Err(error) => {
            tracing::error!(%error, "no se pudo preparar la conexión con el LCU");
            return;
        }
    };
    let mut client = WatchClient::new(lcu, WindowsPowerControl, TokioClock)
        .with_seed(RandomState::new().hash_one(1_u8));
    client
        .run(&mut locator, &mut inbox, |current| {
            publish(&app, &status, agent, &current);
        })
        .await;
}

fn publish(
    app: &AppHandle,
    status: &watch::Sender<StatusView>,
    agent: &watch::Sender<AgentStatus>,
    current: &AgentStatus,
) {
    let view = StatusView::from(current.clone());
    status.send_replace(view);
    agent.send_replace(current.clone());
    tray::refresh(app);
    if let Err(error) = app.emit(STATUS_EVENT, view) {
        tracing::warn!(%error, "no se pudo avisar el estado a la ventana");
    }
}
