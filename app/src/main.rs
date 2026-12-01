//! Agente de PC de Shibals Lobby: app de bandeja que habla con el cliente de LoL y duerme
//! durante la partida. Sin ventana al arrancar; sin consola en release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod agent_loop;
mod capped_daily_writer;
mod client_dir;
mod composition;
mod data_paths;
mod desktop;
mod device_name;
mod diagnostics_window;
mod lcu_relay;
mod link_loop;
mod link_view;
mod logging;
mod pairing_window;
mod server_config;
mod startup_error;
mod status_view;
mod tokio_clock;
mod tray;
mod tray_icon;
mod updater;
mod watch_feed;

use std::process::ExitCode;

fn main() -> ExitCode {
    match composition::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "el agente no pudo arrancar");
            ExitCode::FAILURE
        }
    }
}
