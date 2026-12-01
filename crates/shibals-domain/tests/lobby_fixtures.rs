//! Respuestas reales de las colas y los amigos del cliente (`tests/fixtures/lobby/`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::fs;
use std::path::PathBuf;

use shibals_domain::friend_directory::{
    FriendDirectory, FriendIdSource, FriendStatus, parse_friends,
};
use shibals_domain::queue_catalog::{QueueCatalog, QueueCategory, QueueId};

fn fixture(name: &str) -> Vec<u8> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/lobby")
        .join(name);
    fs::read(path).unwrap()
}

#[test]
fn real_las_colas_disponibles_sin_tft_ni_ocultas_ni_personalizadas() {
    let catalog = QueueCatalog::from_lcu(&fixture("real-queues.json")).unwrap();
    let mut ids: Vec<u32> = catalog
        .queues()
        .as_slice()
        .iter()
        .map(|queue| queue.queue_id.get())
        .collect();
    ids.sort_unstable();

    assert_eq!(
        ids,
        [400, 420, 440, 450, 480, 870, 880, 890, 1750, 2400, 4320]
    );
}

#[test]
fn real_la_grieta_pide_lineas_y_la_cooperativa_va_en_contra_ia() {
    let catalog = QueueCatalog::from_lcu(&fixture("real-queues.json")).unwrap();
    let queue = |id| catalog.find(QueueId::from_lcu(id).unwrap()).unwrap();

    let flex = queue(440);
    assert!(flex.uses_positions && flex.ranked);
    assert_eq!(flex.name.as_str(), "Ranked Flex");
    assert_eq!(queue(400).name.as_str(), "Draft Pick");
    assert_eq!(queue(4320).category, QueueCategory::VsAi);
    assert_eq!(queue(870).category, QueueCategory::VsAi);
    assert_eq!((queue(1750).map_id, queue(1750).max_players), (30, 18));
    assert!(!queue(450).uses_positions);
}

#[test]
fn real_la_lista_que_sale_es_chica() {
    let catalog = QueueCatalog::from_lcu(&fixture("real-queues.json")).unwrap();

    let json = serde_json::to_string(&catalog.queues()).unwrap();

    assert!(json.len() < 2_000, "{} bytes", json.len());
}

#[test]
fn real_solo_los_amigos_conectados_en_el_lol() {
    let friends = parse_friends(&fixture("real-friends.json")).unwrap();

    let found: Vec<(&str, FriendStatus)> = friends
        .as_slice()
        .iter()
        .map(|friend| (friend.name.as_str(), friend.status))
        .collect();
    assert_eq!(
        found,
        [
            ("Amigo2#LAS2", FriendStatus::Busy),
            ("Amigo1#LAS1", FriendStatus::Away),
            ("Amigo3#LAS3", FriendStatus::Away),
        ]
    );
}

#[test]
fn real_ni_summoner_id_ni_puuid_salen_en_la_lista() {
    let friends = parse_friends(&fixture("real-friends.json")).unwrap();
    let directory = FriendDirectory::assign(&friends, &mut FriendIdSource::new(9));

    let json = serde_json::to_string(&directory.invitable()).unwrap();

    assert!(!json.contains("1000000001") && !json.contains("00000000-0000"));
}
