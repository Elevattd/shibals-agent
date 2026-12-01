//! El vigilante del `lockfile` contra una carpeta real del disco (no hace falta el cliente).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use shibals_core::ports::{LcuLocator, LocatorEvent};
use shibals_lcu::lockfile_locator::LockfileLocator;

/// Tope de espera de cada aviso: si `notify` no avisa, el test falla en vez de colgarse.
const WAIT: Duration = Duration::from_secs(5);

fn scratch_dir(name: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("shibals-{name}-{nanos}"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

async fn next(locator: &mut LockfileLocator) -> LocatorEvent {
    tokio::time::timeout(WAIT, locator.next_change())
        .await
        .expect("sin aviso")
        .expect("terminó")
}

#[tokio::test]
async fn avisa_cuando_aparece_y_cuando_se_borra_el_lockfile() {
    let dir = scratch_dir("aparece");
    let mut locator = LockfileLocator::watch(&dir).unwrap();

    std::fs::write(dir.join("lockfile"), "LeagueClient:10:50000:abc:https").unwrap();
    let appeared = next(&mut locator).await;
    std::fs::remove_file(dir.join("lockfile")).unwrap();
    let removed = next(&mut locator).await;

    assert!(matches!(appeared, LocatorEvent::Appeared(c) if c.port() == 50000));
    assert!(matches!(removed, LocatorEvent::Removed));
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn informa_al_arrancar_si_el_cliente_ya_estaba_abierto() {
    let dir = scratch_dir("abierto");
    std::fs::write(dir.join("lockfile"), "LeagueClient:10:50001:abc:https").unwrap();
    let mut locator = LockfileLocator::watch(&dir).unwrap();

    let initial = next(&mut locator).await;

    assert!(matches!(initial, LocatorEvent::Appeared(c) if c.port() == 50001));
    std::fs::remove_dir_all(dir).unwrap();
}

#[tokio::test]
async fn ignora_los_demas_archivos_de_la_carpeta() {
    let dir = scratch_dir("otros");
    let mut locator = LockfileLocator::watch(&dir).unwrap();

    std::fs::write(dir.join("debug.log"), "x").unwrap();
    let nothing = tokio::time::timeout(Duration::from_millis(300), locator.next_change()).await;

    assert!(nothing.is_err(), "no tenía que avisar");
    std::fs::remove_dir_all(dir).unwrap();
}
