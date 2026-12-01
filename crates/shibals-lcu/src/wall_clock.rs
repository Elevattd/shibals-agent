//! La hora de la PC en milisegundos desde 1970: la misma base que usa el LCU en
//! `internalNowInEpochMs`.

use std::time::{SystemTime, UNIX_EPOCH};

/// Milisegundos desde 1970 según el reloj de la PC (0 si el reloj está antes de 1970).
#[must_use]
pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}
