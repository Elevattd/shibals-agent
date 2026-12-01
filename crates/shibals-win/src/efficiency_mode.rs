//! Modo eficiencia de Windows 11 (EcoQoS) y prioridad baja para el proceso del agente, y cómo
//! salir de él antes de lanzar el instalador de una actualización.

use std::ffi::c_void;

use windows::Win32::System::Threading::{
    GetCurrentProcess, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, PROCESS_CREATION_FLAGS,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling, SetPriorityClass,
    SetProcessInformation,
};

use crate::error::WinError;

/// Pone el proceso en modo eficiencia (EcoQoS) y prioridad `IDLE`.
///
/// EcoQoS es `ProcessPowerThrottling` con `EXECUTION_SPEED`; con las dos cosas, el Administrador
/// de tareas muestra la hoja verde. Así, aunque algo se despierte, Windows le da lo mínimo y
/// nunca le quita al juego.
///
/// # Errors
///
/// [`WinError`] si Windows rechaza alguna de las dos cosas (en Windows 10 viejo, EcoQoS no
/// existe: se registra y se sigue).
pub fn enter_efficiency_mode() -> Result<(), WinError> {
    set_power_throttling(Throttling::EcoQos)?;
    set_priority(IDLE_PRIORITY_CLASS)
}

/// Sale del modo eficiencia: prioridad normal y sin EcoQoS.
///
/// Se llama justo antes de lanzar el instalador de una actualización, que **hereda la prioridad** del agente: con `IDLE` y la CPU
/// ocupada (el juego, una compilación) el instalador se quedaba sin CPU a mitad de camino.
///
/// # Errors
///
/// [`WinError`] si Windows rechaza alguna de las dos cosas.
pub fn leave_efficiency_mode() -> Result<(), WinError> {
    set_power_throttling(Throttling::Off)?;
    set_priority(NORMAL_PRIORITY_CLASS)
}

/// Si Windows frena el proceso para ahorrar energía.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Throttling {
    /// EcoQoS: el modo eficiencia (la hoja verde).
    EcoQos,
    /// Sin freno: Windows decide como con cualquier proceso.
    Off,
}

fn set_power_throttling(throttling: Throttling) -> Result<(), WinError> {
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: match throttling {
            Throttling::EcoQos => PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            Throttling::Off => 0,
        },
    };
    // Mide 12 bytes: entra siempre en un u32 (si no, Windows rechaza el tamaño y es un error).
    let size = u32::try_from(size_of::<PROCESS_POWER_THROTTLING_STATE>()).unwrap_or(u32::MAX);
    // SAFETY: `GetCurrentProcess` devuelve un pseudo-handle siempre válido para este proceso.
    // `state` vive en la pila durante toda la llamada, su tipo es el que pide
    // `ProcessPowerThrottling` y `size` es exactamente su tamaño.
    unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            (&raw const state).cast::<c_void>(),
            size,
        )
    }
    .map_err(|source| WinError::api("SetProcessInformation", source))
}

fn set_priority(class: PROCESS_CREATION_FLAGS) -> Result<(), WinError> {
    // SAFETY: el pseudo-handle del proceso actual es siempre válido y la clase de prioridad es
    // una constante de Windows.
    unsafe { SetPriorityClass(GetCurrentProcess(), class) }
        .map_err(|source| WinError::api("SetPriorityClass", source))
}
