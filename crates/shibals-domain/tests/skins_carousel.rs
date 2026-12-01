//! El carrusel real de Jhin, del cliente (`tests/fixtures/skins/`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use std::fs;
use std::path::PathBuf;

use shibals_domain::skins::{MySkins, SkinId};

fn jhin() -> MySkins {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/skins/real-carousel-jhin.json");
    MySkins::from_carousel(&fs::read(path).unwrap()).unwrap()
}

fn skin(id: i64) -> SkinId {
    SkinId::from_lcu(id).unwrap()
}

#[test]
fn real_se_queda_con_las_8_skins_y_28_chromas_desbloqueados() {
    let skins = jhin();

    assert_eq!((skins.skin_count(), skins.chroma_count()), (8, 28));
}

#[test]
fn real_los_chromas_salen_de_child_skins_con_sus_colores() {
    let json = serde_json::to_value(jhin()).unwrap();
    let outlaw = json
        .as_array()
        .unwrap()
        .iter()
        .find(|skin| skin["id"] == 202_001)
        .unwrap();

    assert_eq!(outlaw["chromas"].as_array().unwrap().len(), 7);
    assert_eq!(
        outlaw["chromas"][3],
        serde_json::json!({ "id": 202_010, "colors": ["#2756CE", "#2756CE"] })
    );
}

#[test]
fn real_filtra_las_bloqueadas_y_sus_chromas() {
    let skins = jhin();

    // Base, una skin y un chroma desbloqueados.
    for owned in [202_000, 202_001, 202_034] {
        assert!(skins.contains(skin(owned)), "{owned}");
    }
    // Skin bloqueada, chroma de una bloqueada y chroma bloqueado de una desbloqueada.
    for locked in [202_005, 202_048, 202_006] {
        assert!(!skins.contains(skin(locked)), "{locked}");
    }
}
