//! Integración contra el cliente de LoL real, abierto y logueado. Se saltea sin `LCU_TEST=1`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use serde_json::json;
use shibals_core::apply_rune_page::{ApplyRunePageError, apply_rune_page};
use shibals_core::ports::LcuPort;
use shibals_domain::champ_select::Position;
use shibals_domain::champion_id::ChampionId;
use shibals_domain::game_phase::GamePhase;
use shibals_domain::lcu_credentials::LcuCredentials;
use shibals_domain::recommended_runes::{MapId, RecommendationKey};
use shibals_domain::rune_page::{RUNE_PAGE_NAME, RunePage};
use shibals_domain::skins::SkinId;
use shibals_lcu::install_dir::find_install_dir;
use shibals_lcu::lcu_adapter::LcuAdapter;

fn enabled() -> bool {
    std::env::var("LCU_TEST").is_ok_and(|value| value == "1")
}

#[tokio::test]
async fn encuentra_el_cliente_real_y_lee_la_fase() {
    if !enabled() {
        eprintln!("salteado: correr con LCU_TEST=1 y el cliente abierto");
        return;
    }
    let dir = find_install_dir().expect("no se encontró la carpeta de LoL");
    let raw = std::fs::read(dir.join("lockfile")).expect("el cliente tiene que estar abierto");
    let credentials = LcuCredentials::parse_lockfile(&raw).unwrap();
    let mut lcu = LcuAdapter::new().unwrap();

    lcu.connect(&credentials)
        .await
        .expect("TLS o clave rechazados");
    let phase = lcu.current_phase().await.unwrap();

    assert_ne!(phase, GamePhase::Unknown, "fase desconocida");
}

/// Solo lectura: lee las páginas de runas y si hay lugar para otra, sin escribir ni
/// borrar nada.
#[tokio::test]
async fn lee_las_paginas_de_runas_del_cliente_real_sin_tocarlas() {
    if !enabled() {
        eprintln!("salteado: correr con LCU_TEST=1 y el cliente abierto");
        return;
    }
    let dir = find_install_dir().expect("no se encontró la carpeta de LoL");
    let raw = std::fs::read(dir.join("lockfile")).expect("el cliente tiene que estar abierto");
    let credentials = LcuCredentials::parse_lockfile(&raw).unwrap();
    let mut lcu = LcuAdapter::new().unwrap();
    lcu.connect(&credentials)
        .await
        .expect("TLS o clave rechazados");

    let pages = lcu.rune_pages().await.unwrap();
    let can_add = lcu.can_add_rune_page().await.unwrap();

    eprintln!("{} páginas, lugar para otra: {can_add}", pages.len());
    assert!(!pages.is_empty(), "una cuenta siempre tiene alguna página");
}

/// Escribe: aplica una página como lo haría el celular. Edita o crea "Shibals"; con
/// las páginas llenas tiene que contestar `PagesFull` sin tocar ninguna. Aparte de `LCU_TEST`,
/// pide `LCU_TEST_RUNES=1` porque puede crear la página "Shibals" en la cuenta.
#[tokio::test]
async fn aplica_la_pagina_shibals_sin_borrar_ninguna_del_jugador() {
    if !enabled() || std::env::var("LCU_TEST_RUNES").as_deref() != Ok("1") {
        eprintln!("salteado: correr con LCU_TEST=1, LCU_TEST_RUNES=1 y el cliente abierto");
        return;
    }
    let dir = find_install_dir().expect("no se encontró la carpeta de LoL");
    let raw = std::fs::read(dir.join("lockfile")).expect("el cliente tiene que estar abierto");
    let credentials = LcuCredentials::parse_lockfile(&raw).unwrap();
    let mut lcu = LcuAdapter::new().unwrap();
    lcu.connect(&credentials)
        .await
        .expect("TLS o clave rechazados");
    let page = RunePage::parse(&json!({
        "primaryStyleId": 8000,
        "subStyleId": 8300,
        "selectedPerkIds": [8005, 9111, 9104, 8014, 8347, 8304, 5005, 5008, 5001],
    }))
    .unwrap();
    let before = lcu.rune_pages().await.unwrap();

    let result = apply_rune_page(&mut lcu, page).await;
    let after = lcu.rune_pages().await.unwrap();

    eprintln!("resultado: {result:?}");
    for page in &before {
        assert!(
            after.iter().any(|kept| kept.id == page.id),
            "se perdió la página {}",
            page.id
        );
    }
    match result {
        Ok(()) => assert!(after.iter().any(|page| page.name == RUNE_PAGE_NAME)),
        Err(ApplyRunePageError::PagesFull) => assert_eq!(after.len(), before.len()),
        Err(error) => panic!("el LCU rechazó la página: {error}"),
    }
}

/// Skins: con el campeón confirmado en una champ select, lee el carrusel, elige otra
/// skin (un chroma si hay) y la vuelve a dejar como estaba. Aparte de `LCU_TEST`, pide
/// `LCU_TEST_SKINS=1` porque cambia la skin elegida.
#[tokio::test]
async fn lee_las_skins_y_elige_un_chroma_en_la_champ_select_real() {
    if !enabled() || std::env::var("LCU_TEST_SKINS").as_deref() != Ok("1") {
        eprintln!("salteado: correr con LCU_TEST=1, LCU_TEST_SKINS=1 y un campeón confirmado");
        return;
    }
    let dir = find_install_dir().expect("no se encontró la carpeta de LoL");
    let raw = std::fs::read(dir.join("lockfile")).expect("el cliente tiene que estar abierto");
    let credentials = LcuCredentials::parse_lockfile(&raw).unwrap();
    let mut lcu = LcuAdapter::new().unwrap();
    lcu.connect(&credentials)
        .await
        .expect("TLS o clave rechazados");
    let before = lcu
        .champ_select()
        .await
        .unwrap()
        .expect("tiene que haber una champ select");
    assert!(
        before.my_locked_champion().is_some(),
        "confirmá un campeón antes de correrlo"
    );

    let skins = lcu.skin_carousel().await.unwrap();
    let chosen = serde_json::to_value(skins).unwrap();
    let target = chosen
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|skin| {
            skin["chromas"]
                .as_array()
                .unwrap()
                .iter()
                .map(|chroma| chroma["id"].as_i64().unwrap())
                .chain(std::iter::once(skin["id"].as_i64().unwrap()))
        })
        .filter_map(SkinId::from_lcu)
        .find(|id| Some(*id) != before.selected_skin_id)
        .expect("hace falta al menos una skin o chroma además de la elegida");
    eprintln!(
        "{} skins y {} chromas desbloqueados; se elige {}",
        skins.skin_count(),
        skins.chroma_count(),
        target.get()
    );

    lcu.select_skin(target).await.unwrap();
    let after = lcu.champ_select().await.unwrap().unwrap();
    if let Some(original) = before.selected_skin_id {
        lcu.select_skin(original).await.unwrap();
    }

    assert_eq!(after.selected_skin_id, Some(target));
}

/// Runas recomendadas, solo lectura: lee el mapa de la partida y las recomendadas de
/// Pantheon en top y sin posición. Anda en el lobby (no hace falta una champ select).
#[tokio::test]
async fn lee_el_mapa_y_las_runas_recomendadas_del_cliente_real() {
    if !enabled() {
        eprintln!("salteado: correr con LCU_TEST=1 y el cliente abierto");
        return;
    }
    let dir = find_install_dir().expect("no se encontró la carpeta de LoL");
    let raw = std::fs::read(dir.join("lockfile")).expect("el cliente tiene que estar abierto");
    let credentials = LcuCredentials::parse_lockfile(&raw).unwrap();
    let mut lcu = LcuAdapter::new().unwrap();
    lcu.connect(&credentials)
        .await
        .expect("TLS o clave rechazados");
    let map = lcu.current_map().await;
    eprintln!("mapa: {map:?}");
    let key = |position| RecommendationKey {
        champion: ChampionId::from_lcu(80).unwrap(),
        position,
        map: MapId::SUMMONERS_RIFT,
    };

    let top = lcu
        .recommended_runes(key(Some(Position::Top)))
        .await
        .unwrap();
    let anywhere = lcu.recommended_runes(key(None)).await.unwrap();

    eprintln!("top: {}", serde_json::to_string(&top).unwrap());
    eprintln!(
        "sin posición: {}",
        serde_json::to_string(&anywhere).unwrap()
    );
    assert_eq!(top.len(), 3);
    assert_eq!(anywhere.len(), 3);
    assert_ne!(
        top, anywhere,
        "en top tienen que ser las de top, no las de soporte"
    );
}

/// Solo lectura: las colas disponibles, los amigos invitables y el lobby actual (si hay).
#[tokio::test]
async fn lee_las_colas_los_amigos_y_el_lobby_del_cliente_real() {
    if !enabled() {
        eprintln!("salteado: correr con LCU_TEST=1 y el cliente abierto");
        return;
    }
    let dir = find_install_dir().expect("no se encontró la carpeta de LoL");
    let raw = std::fs::read(dir.join("lockfile")).expect("el cliente tiene que estar abierto");
    let credentials = LcuCredentials::parse_lockfile(&raw).unwrap();
    let mut lcu = LcuAdapter::new().unwrap();
    lcu.connect(&credentials)
        .await
        .expect("TLS o clave rechazados");

    let started = std::time::Instant::now();
    let queues = lcu.queues().await.unwrap();
    let queues_took = started.elapsed();
    let friends = lcu.friends().await.unwrap();
    let friends_took = started.elapsed().saturating_sub(queues_took);
    let lobby = lcu.lobby().await.unwrap();

    eprintln!("colas en {queues_took:?}, amigos en {friends_took:?}");
    eprintln!(
        "colas: {}",
        serde_json::to_string(&queues.queues()).unwrap()
    );
    eprintln!("amigos invitables: {}", friends.len());
    eprintln!("lobby: {lobby:?}");
    assert!(!queues.queues().is_empty());
}
