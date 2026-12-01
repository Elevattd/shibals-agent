//! Arma el agente a mano (sin framework de DI) y arranca Tauri.
//!
//! Hilos: el principal (bucle de ventanas y bandeja de Tauri), el del agente (runtime `tokio`
//! `current_thread`, que también atiende las tareas de Tauri y corre, una al lado de la otra, la
//! vigilancia del cliente de LoL, el canal con el server y el updater) y el de
//! `notify`. Los logs se escriben en el momento, sin hilo propio.

use std::time::Duration;

use tauri::{AppHandle, RunEvent};
use tokio::runtime::Runtime;
use tokio::sync::watch;

use shibals_core::link_supervisor::LinkStatus;
use shibals_core::watch_client::AgentStatus;

use crate::link_view::{self, LinkState};
use crate::startup_error::StartupError;
use crate::status_view::{self, AgentState, StatusState, StatusView};
use crate::{
    agent_loop, device_name, lcu_relay, link_loop, logging, pairing_window, tray, updater,
};

/// Cuánto vive un hilo de reserva de tokio sin trabajo. Por defecto son 10 s.
const BLOCKING_THREAD_KEEP_ALIVE: Duration = Duration::from_secs(1);

/// Nombre del hilo del agente (se ve en los volcados y en el Administrador de tareas).
const AGENT_THREAD: &str = "shibals-agent";

/// Arranca todo y bloquea hasta que el usuario elige "Salir".
///
/// # Errors
///
/// [`StartupError`] si no se pudieron armar los logs, el runtime o Tauri.
pub fn run() -> Result<(), StartupError> {
    logging::init()?;
    enter_efficiency_mode();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        // La resolución del nombre del server (al conectar) corre en un hilo de reserva de tokio;
        // con esta espera se va enseguida y en reposo no queda ningún hilo de más.
        .thread_keep_alive(BLOCKING_THREAD_KEEP_ALIVE)
        .build()
        .map_err(StartupError::Runtime)?;
    // Tauri usa este runtime en vez de crear uno multihilo propio.
    tauri::async_runtime::set(runtime.handle().clone());
    let (status_sender, status_receiver) = watch::channel(StatusView::from(AgentStatus::WAITING));
    let (agent_sender, agent_receiver) = watch::channel(AgentStatus::WAITING);
    let (link_sender, link_receiver) = watch::channel(None::<LinkStatus>);
    let device_name = device_name::current();
    let app = tauri::Builder::default()
        // Instancia única (tiene que ser el primer plugin): abrir el acceso directo con el agente
        // corriendo solo trae su ventana de vinculación, que dice cómo está la PC.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            pairing_window::open(app);
        }))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(StatusState(status_receiver))
        .manage(AgentState(agent_receiver))
        .manage(LinkState {
            status: link_receiver,
            device_name: device_name.clone(),
        })
        .invoke_handler(tauri::generate_handler![
            status_view::agent_status,
            link_view::link_status,
            link_view::open_pairing_page
        ])
        .setup(move |app| {
            tray::create(app.handle())?;
            let channels = Channels {
                status: status_sender,
                agent: agent_sender,
                link: link_sender,
                device_name,
            };
            spawn_agent(runtime, app.handle().clone(), channels)?;
            Ok(())
        })
        .build(tauri::generate_context!())?;
    app.run(keep_running_without_windows);
    Ok(())
}

fn enter_efficiency_mode() {
    match shibals_win::efficiency_mode::enter_efficiency_mode() {
        Ok(()) => tracing::info!("modo eficiencia activado"),
        Err(error) => tracing::warn!(%error, "no se pudo activar el modo eficiencia"),
    }
}

/// Los canales con que el hilo del agente publica su estado.
struct Channels {
    status: watch::Sender<StatusView>,
    agent: watch::Sender<AgentStatus>,
    link: watch::Sender<Option<LinkStatus>>,
    device_name: String,
}

fn spawn_agent(runtime: Runtime, app: AppHandle, channels: Channels) -> Result<(), StartupError> {
    std::thread::Builder::new()
        .name(AGENT_THREAD.to_owned())
        .spawn(move || runtime.block_on(run_agent(app, channels)))
        .map_err(StartupError::AgentThread)?;
    Ok(())
}

/// Las mitades del agente en el mismo hilo: el cliente de LoL, el server y el updater. El canal
/// le pasa al vigilante los comandos y la configuración de la cuenta por el relay.
async fn run_agent(app: AppHandle, channels: Channels) {
    let Channels {
        status,
        agent,
        link,
        device_name,
    } = channels;
    let (relay, inbox) = lcu_relay::channel();
    tokio::join!(
        agent_loop::run(app.clone(), status, &agent, inbox),
        updater::run(app.clone(), agent.subscribe(), link.subscribe()),
        link_loop::run(app, link, agent.subscribe(), relay, device_name),
    );
}

/// El agente vive en la bandeja: cerrar la última ventana no lo termina; "Salir" sí.
fn keep_running_without_windows(_app: &AppHandle, event: RunEvent) {
    if let RunEvent::ExitRequested {
        api, code: None, ..
    } = event
    {
        api.prevent_exit();
    }
}
