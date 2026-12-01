//! Vigila el `lockfile` del cliente con `notify` (`ReadDirectoryChangesW`): cero polling.
//!
//! El cliente crea el `lockfile` al abrirse y lo borra al cerrarse. El
//! vigilante solo avisa "algo cambió" por un canal de capacidad 1 (los avisos seguidos se
//! juntan en uno) y el locator relee el archivo y compara con lo último que informó.

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use shibals_core::ports::{LcuLocator, LocatorEvent};
use shibals_domain::lcu_credentials::{LcuCredentials, LcuSessionId, MAX_LOCKFILE_BYTES};
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TrySendError;
use zeroize::Zeroizing;

use crate::error::LcuAdapterError;

/// Nombre del archivo que escribe el cliente en su carpeta de instalación.
const LOCKFILE_NAME: &str = "lockfile";

/// Avisos pendientes como máximo: con uno alcanza, porque se relee el archivo entero.
const SIGNAL_CAPACITY: usize = 1;

/// Lo que se encontró al leer el `lockfile`.
enum LockfileState {
    /// No está: el cliente está cerrado.
    Absent,
    /// Está y se pudo interpretar.
    Present(LcuCredentials),
    /// Está pero no se pudo leer o está a medio escribir: se espera el próximo aviso.
    Unreadable,
}

/// Vigilante del `lockfile` en la carpeta de instalación.
pub struct LockfileLocator {
    lockfile: PathBuf,
    signals: mpsc::Receiver<()>,
    reported: Option<LcuSessionId>,
    initial_state_reported: bool,
    _watcher: RecommendedWatcher,
}

impl LockfileLocator {
    /// Empieza a vigilar la carpeta de instalación (sin subcarpetas).
    ///
    /// # Errors
    ///
    /// [`LcuAdapterError::Watch`] si Windows no deja vigilar la carpeta.
    pub fn watch(install_dir: &Path) -> Result<Self, LcuAdapterError> {
        let (sender, signals) = mpsc::channel(SIGNAL_CAPACITY);
        let mut watcher = notify::recommended_watcher(move |result| forward(&sender, result))?;
        watcher.watch(install_dir, RecursiveMode::NonRecursive)?;
        Ok(Self {
            lockfile: install_dir.join(LOCKFILE_NAME),
            signals,
            reported: None,
            initial_state_reported: false,
            _watcher: watcher,
        })
    }

    /// Relee el `lockfile` y devuelve el cambio respecto de lo último informado, si hubo.
    fn detect_change(&mut self) -> Option<LocatorEvent> {
        match read_lockfile(&self.lockfile) {
            LockfileState::Unreadable => None,
            LockfileState::Absent => self.reported.take().map(|_| LocatorEvent::Removed),
            LockfileState::Present(credentials) => {
                let session = Some(credentials.session());
                if session == self.reported {
                    return None;
                }
                self.reported = session;
                Some(LocatorEvent::Appeared(credentials))
            }
        }
    }
}

impl LcuLocator for LockfileLocator {
    async fn next_change(&mut self) -> Option<LocatorEvent> {
        if !self.initial_state_reported {
            self.initial_state_reported = true;
            if let Some(change) = self.detect_change() {
                return Some(change);
            }
        }
        loop {
            self.signals.recv().await?;
            if let Some(change) = self.detect_change() {
                return Some(change);
            }
        }
    }
}

/// Corre en el hilo de `notify`: solo deja un aviso si el evento toca el `lockfile`.
fn forward(sender: &mpsc::Sender<()>, result: notify::Result<Event>) {
    match result {
        Ok(event) if touches_lockfile(&event) => match sender.try_send(()) {
            // Lleno: ya hay un aviso pendiente y alcanza con ese.
            Ok(()) | Err(TrySendError::Full(())) => {}
            Err(TrySendError::Closed(())) => tracing::debug!("el locator ya no escucha"),
        },
        Ok(_) => {}
        Err(error) => tracing::warn!(%error, "error del vigilante del lockfile"),
    }
}

fn touches_lockfile(event: &Event) -> bool {
    event
        .paths
        .iter()
        .any(|path| path.file_name().is_some_and(|name| name == LOCKFILE_NAME))
}

/// Lee el `lockfile` con tope de tamaño; el buffer (que tiene la clave) se borra al soltarlo.
fn read_lockfile(path: &Path) -> LockfileState {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return LockfileState::Absent,
        Err(error) => {
            tracing::debug!(%error, "no se pudo abrir el lockfile");
            return LockfileState::Unreadable;
        }
    };
    let mut raw = Zeroizing::new(Vec::with_capacity(MAX_LOCKFILE_BYTES));
    let limit = u64::try_from(MAX_LOCKFILE_BYTES)
        .unwrap_or(u64::MAX)
        .saturating_add(1);
    if let Err(error) = file.take(limit).read_to_end(&mut raw) {
        tracing::debug!(%error, "no se pudo leer el lockfile");
        return LockfileState::Unreadable;
    }
    match LcuCredentials::parse_lockfile(&raw) {
        Ok(credentials) => LockfileState::Present(credentials),
        Err(error) => {
            tracing::debug!(%error, "lockfile a medio escribir o inválido");
            LockfileState::Unreadable
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use notify::Event;
    use notify::event::{CreateKind, EventKind};

    use super::touches_lockfile;

    fn event_on(path: &str) -> Event {
        Event::new(EventKind::Create(CreateKind::File)).add_path(PathBuf::from(path))
    }

    #[test]
    fn reacciona_solo_a_cambios_del_lockfile() {
        assert!(touches_lockfile(&event_on(
            r"D:\Riot Games\League of Legends\lockfile"
        )));
        assert!(!touches_lockfile(&event_on(
            r"D:\Riot Games\League of Legends\debug.log"
        )));
    }
}
