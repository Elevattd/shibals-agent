//! Arrancar con Windows instalado desde la Microsoft Store: la tarea de inicio
//! `ShibalsStartup` que declara el manifiesto del paquete (`windows.startupTask`, activada
//! por defecto). Windows la muestra en el Administrador de tareas → Aplicaciones de inicio.
//!
//! Las llamadas son de `WinRT` y esperan su resultado en el lugar (`join`): las hace la bandeja,
//! cuando el usuario toca el menú, y tardan milisegundos.

use windows::ApplicationModel::{StartupTask, StartupTaskState};
use windows::core::h;

use crate::error::WinError;

/// La tarea de inicio del paquete (el `TaskId` de `app/msix/AppxManifest.xml`).
fn task() -> Result<StartupTask, WinError> {
    StartupTask::GetAsync(h!("ShibalsStartup"))
        .and_then(|operation| operation.join())
        .map_err(|error| WinError::api("StartupTask.GetAsync", error))
}

/// Si la tarea está activada (por el usuario o por una política).
pub fn is_enabled() -> Result<bool, WinError> {
    let state = task()?
        .State()
        .map_err(|error| WinError::api("StartupTask.State", error))?;
    Ok(is_on(state))
}

/// Pide activarla. Si el usuario la apagó desde Windows, Windows no deja prenderla desde la app.
pub fn enable() -> Result<(), WinError> {
    let state = task()?
        .RequestEnableAsync()
        .and_then(|operation| operation.join())
        .map_err(|error| WinError::api("StartupTask.RequestEnableAsync", error))?;
    if is_on(state) {
        Ok(())
    } else {
        Err(WinError::StartupDisabledByUser)
    }
}

/// La apaga.
pub fn disable() -> Result<(), WinError> {
    task()?
        .Disable()
        .map_err(|error| WinError::api("StartupTask.Disable", error))
}

/// Si un estado de la tarea significa que arranca con Windows.
fn is_on(state: StartupTaskState) -> bool {
    state == StartupTaskState::Enabled || state == StartupTaskState::EnabledByPolicy
}

#[cfg(test)]
mod tests {
    use windows::ApplicationModel::StartupTaskState;

    use super::is_on;

    #[test]
    fn activada_por_el_usuario_o_por_una_politica_arranca_con_windows() {
        assert!(is_on(StartupTaskState::Enabled));
        assert!(is_on(StartupTaskState::EnabledByPolicy));
    }

    #[test]
    fn apagada_de_cualquier_forma_no_arranca() {
        assert!(!is_on(StartupTaskState::Disabled));
        assert!(!is_on(StartupTaskState::DisabledByUser));
        assert!(!is_on(StartupTaskState::DisabledByPolicy));
    }
}
