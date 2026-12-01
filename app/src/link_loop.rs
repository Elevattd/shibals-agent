//! El hilo del agente, segunda mitad: vincula la PC y mantiene el canal con el server. Compone el
//! caso de uso `LinkSupervisor` con sus adaptadores y publica cada paso en la bandeja y en la
//! ventana de vinculación.

use std::hash::{BuildHasher, RandomState};

use shibals_core::link_supervisor::{LinkDeps, LinkIdentity, LinkStatus, LinkSupervisor};
use shibals_core::reconnect_policy::ReconnectPolicy;
use shibals_core::watch_client::AgentStatus;
use shibals_link::pairing_client::PairingClient;
use shibals_link::ws_link::WsLink;
use shibals_win::dpapi_vault::DpapiVault;
use tauri::{AppHandle, Emitter};
use tokio::sync::watch;

use crate::desktop::AppDesktop;
use crate::lcu_relay::ChannelRelay;
use crate::link_view::{LINK_EVENT, LinkView};
use crate::tokio_clock::TokioClock;
use crate::watch_feed::WatchFeed;
use crate::{data_paths, pairing_window, server_config, tray};

/// Qué hace la ventana de vinculación con cada estado: se abre sola con el primer código de una
/// vinculación (el dueño lo tiene que ver), y no se vuelve a abrir con los que siguen a un
/// vencimiento. Se rearma al conectar.
#[derive(Debug, Default)]
struct PairingPrompt {
    shown: bool,
}

impl PairingPrompt {
    /// Si hay que abrir la ventana con este estado.
    const fn should_open(&mut self, status: &LinkStatus) -> bool {
        match status {
            LinkStatus::WaitingConfirmation { .. } if !self.shown => {
                self.shown = true;
                true
            }
            LinkStatus::Connecting | LinkStatus::Connected => {
                self.shown = false;
                false
            }
            _ => false,
        }
    }
}

/// Corre hasta que el agente termine. Si la dirección del server no sirve o no se puede armar
/// el canal, lo registra y el agente sigue con el LCU solo.
pub async fn run(
    app: AppHandle,
    link: watch::Sender<Option<LinkStatus>>,
    agent: watch::Receiver<AgentStatus>,
    relay: ChannelRelay,
    device_name: String,
) {
    let view_name = device_name.clone();
    let Some(mut supervisor) = build(&app, agent, relay, device_name) else {
        return;
    };
    let mut prompt = PairingPrompt::default();
    supervisor
        .run(|status| {
            if prompt.should_open(&status) {
                pairing_window::open(&app);
            }
            publish(&app, &link, &view_name, status);
        })
        .await;
}

type Supervisor = LinkSupervisor<
    DpapiVault,
    PairingClient,
    AppDesktop,
    WsLink,
    WatchFeed,
    ChannelRelay,
    TokioClock,
>;

fn build(
    app: &AppHandle,
    agent: watch::Receiver<AgentStatus>,
    relay: ChannelRelay,
    device_name: String,
) -> Option<Supervisor> {
    let endpoint = server_config::resolve()
        .inspect_err(|error| tracing::error!(%error, "dirección del server inválida"))
        .ok()?;
    tracing::info!(server = %endpoint.authority(), "canal con el server");
    let vault_file = data_paths::device_file()
        .inspect_err(|error| tracing::error!(%error, "no hay dónde guardar el token"))
        .ok()?;
    let pairing = PairingClient::new(endpoint.clone())
        .inspect_err(|error| tracing::error!(%error, "no se pudo preparar la vinculación"))
        .ok()?;
    let link = WsLink::new(endpoint)
        .inspect_err(|error| tracing::error!(%error, "no se pudo preparar el canal"))
        .ok()?;
    Some(LinkSupervisor::new(
        LinkDeps {
            vault: DpapiVault::new(vault_file),
            pairing,
            desktop: AppDesktop::new(app.clone()),
            link,
            feed: WatchFeed::new(agent),
            relay,
            clock: TokioClock,
        },
        LinkIdentity {
            device_name,
            agent_version: env!("CARGO_PKG_VERSION").to_owned(),
        },
        ReconnectPolicy::new(RandomState::new().hash_one(0_u8)),
    ))
}

fn publish(
    app: &AppHandle,
    link: &watch::Sender<Option<LinkStatus>>,
    device_name: &str,
    status: LinkStatus,
) {
    let view = LinkView::of(Some(&status), device_name);
    link.send_replace(Some(status));
    tray::refresh(app);
    if let Err(error) = app.emit(LINK_EVENT, view) {
        tracing::warn!(%error, "no se pudo avisar la vinculación a la ventana");
    }
}
