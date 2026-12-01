//! Respuestas reales de las runas recomendadas del cliente
//! (`tests/fixtures/recommended-runes/`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::fs;
use std::path::PathBuf;

use shibals_domain::recommended_runes::{RecommendationIndex, RecommendedRunes};

fn fixture(name: &str) -> RecommendedRunes {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/recommended-runes")
        .join(name);
    RecommendedRunes::from_lcu(&fs::read(path).unwrap()).unwrap()
}

fn index(raw: i64) -> RecommendationIndex {
    RecommendationIndex::from_command(raw).unwrap()
}

#[test]
fn real_pantheon_top_trae_tres_paginas_validas_con_hechizos() {
    let runes = fixture("real-pantheon-top-sr.json");
    let first = runes.get(index(0)).unwrap();

    assert_eq!(runes.len(), 3);
    assert_eq!(first.runes().primary_style_id(), 8000);
    assert_eq!(first.runes().sub_style_id(), 8200);
    assert_eq!(
        first.runes().selected_perk_ids(),
        &[8005, 8009, 9105, 8299, 8237, 8210, 5008, 5008, 5001]
    );
    let spells = first.spells().unwrap();
    assert_eq!((spells.spell1_id(), spells.spell2_id()), (4, 14));
}

#[test]
fn real_jhin_en_aram_trae_las_de_aram() {
    let runes = fixture("real-jhin-none-aram.json");
    let second = runes.get(index(1)).unwrap();

    assert_eq!(runes.len(), 3);
    assert_eq!(
        (
            second.runes().primary_style_id(),
            second.runes().sub_style_id()
        ),
        (8100, 8000)
    );
    assert!(runes.get(index(0)).unwrap().spells().is_some());
}

#[test]
fn real_en_el_state_viajan_solo_ids() {
    let json = serde_json::to_string(&fixture("real-pantheon-top-sr.json")).unwrap();

    assert!(json.len() < 600, "{} bytes", json.len());
    assert!(!json.contains("name") && !json.contains("Desc"));
}
