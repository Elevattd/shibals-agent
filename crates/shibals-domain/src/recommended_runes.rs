//! Runas recomendadas por el cliente de LoL: el parser de
//! `GET /lol-perks/v1/recommended-pages/champion/{campeón}/position/{posición}/map/{mapa}` y el
//! `recommendedRunes` del mensaje `state`.
//!
//! Puro: sin E/S. Del LCU se leen solo los estilos, los ids de las 9 runas y los hechizos
//! sugeridos; los textos (nombres, descripciones, íconos, ~25 KB por respuesta) **ni se leen**. Cada
//! recomendación se valida como una página del celular: la que no sirve se descarta.

use serde::{Deserialize, Serialize};

use crate::bounded_list::BoundedList;
use crate::champ_select::Position;
use crate::champion_id::ChampionId;
use crate::rune_page::{PERK_COUNT, RunePage, SummonerSpells};

/// Recomendaciones por campeón como máximo: el cliente manda 3 (confirmado el 30/11/2026).
pub const MAX_RECOMMENDATIONS: usize = 3;

/// Mapa de la partida (`map.id` de `GET /lol-gameflow/v1/session`): 11 es la Grieta del
/// Invocador (y la práctica), 12 el Abismo de los Lamentos (ARAM).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MapId(u16);

impl MapId {
    /// La Grieta del Invocador.
    pub const SUMMONERS_RIFT: Self = Self(11);

    /// Lee un id del LCU: `None` si es 0, negativo o no entra en un `u16`.
    #[must_use]
    pub fn from_lcu(raw: i64) -> Option<Self> {
        u16::try_from(raw).ok().filter(|id| *id > 0).map(Self)
    }

    /// El número.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

/// Para qué se piden las recomendaciones: campeón, posición y mapa. Mientras no cambie, sirven
/// las que ya se pidieron.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecommendationKey {
    /// Campeón del jugador (marcado o confirmado).
    pub champion: ChampionId,
    /// Posición asignada; `None` en las colas que no asignan (a ciegas, ARAM, práctica).
    pub position: Option<Position>,
    /// Mapa.
    pub map: MapId,
}

impl RecommendationKey {
    /// La posición como la pide la ruta del LCU: **en mayúsculas**. En minúsculas, o `NONE`, el
    /// cliente contesta las de la posición por defecto del campeón (confirmado el 30/11/2026).
    #[must_use]
    pub const fn position_segment(&self) -> &'static str {
        match self.position {
            Some(Position::Top) => "TOP",
            Some(Position::Jungle) => "JUNGLE",
            Some(Position::Middle) => "MIDDLE",
            Some(Position::Bottom) => "BOTTOM",
            Some(Position::Utility) => "UTILITY",
            None => "NONE",
        }
    }
}

/// Una recomendación: la página de runas (ya validada) y los hechizos sugeridos, si vienen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(try_from = "RecommendedPageJson", into = "RecommendedPageJson")]
pub struct RecommendedPage {
    runes: RunePage,
    spells: Option<SummonerSpells>,
}

impl RecommendedPage {
    /// Las runas.
    #[must_use]
    pub const fn runes(&self) -> RunePage {
        self.runes
    }

    /// Los hechizos sugeridos (el agente no los pone solo: la web decide).
    #[must_use]
    pub const fn spells(&self) -> Option<SummonerSpells> {
        self.spells
    }
}

/// Cómo viaja una recomendación en el `state`: la forma de `set-rune-page` más `spells`.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecommendedPageJson {
    primary_style_id: u32,
    sub_style_id: u32,
    selected_perk_ids: [u32; PERK_COUNT],
    spells: Option<SpellsJson>,
}

/// Los hechizos sugeridos en el `state`.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpellsJson {
    spell1_id: u32,
    spell2_id: u32,
}

impl From<RecommendedPage> for RecommendedPageJson {
    fn from(page: RecommendedPage) -> Self {
        Self {
            primary_style_id: page.runes.primary_style_id(),
            sub_style_id: page.runes.sub_style_id(),
            selected_perk_ids: *page.runes.selected_perk_ids(),
            spells: page.spells.map(|spells| SpellsJson {
                spell1_id: spells.spell1_id(),
                spell2_id: spells.spell2_id(),
            }),
        }
    }
}

impl TryFrom<RecommendedPageJson> for RecommendedPage {
    type Error = crate::rune_page::SelectionError;

    fn try_from(json: RecommendedPageJson) -> Result<Self, Self::Error> {
        let runes = RunePage::from_ids(
            json.primary_style_id,
            json.sub_style_id,
            json.selected_perk_ids,
        )?;
        let spells = json
            .spells
            .map(|spells| SummonerSpells::from_ids(spells.spell1_id, spells.spell2_id))
            .transpose()?;
        Ok(Self { runes, spells })
    }
}

/// Cuál de las recomendaciones aplicar (`apply-recommended-runes { index }`): de 0 a 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecommendationIndex(u8);

impl RecommendationIndex {
    /// La primera: la que se pone sola con las runas automáticas.
    pub const FIRST: Self = Self(0);

    /// Lee el `index` de un comando: `None` si no es un entero de 0 a 2.
    #[must_use]
    pub fn from_command(raw: i64) -> Option<Self> {
        u8::try_from(raw)
            .ok()
            .filter(|index| usize::from(*index) < MAX_RECOMMENDATIONS)
            .map(Self)
    }

    /// La posición en la lista.
    #[must_use]
    pub fn get(self) -> usize {
        usize::from(self.0)
    }
}

/// Las recomendaciones del campeón del jugador, en el orden del cliente: el `recommendedRunes`
/// de la champ select. Tamaño fijo y `Copy` (~170 bytes), como el resto de la champ select.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RecommendedRunes(BoundedList<RecommendedPage, MAX_RECOMMENDATIONS>);

impl RecommendedRunes {
    /// Sin recomendaciones.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Lee la respuesta del LCU y se queda con las recomendaciones válidas, hasta
    /// [`MAX_RECOMMENDATIONS`]. Una lista vacía es "el cliente no tiene recomendaciones" (un
    /// campeón que no existe, por ejemplo).
    ///
    /// # Errors
    ///
    /// El error de `serde_json` si no es una lista de objetos.
    pub fn from_lcu(raw: &[u8]) -> Result<Self, serde_json::Error> {
        let pages: Vec<LcuRecommendedPage> = serde_json::from_slice(raw)?;
        Ok(Self(BoundedList::truncated_from(
            pages.iter().filter_map(LcuRecommendedPage::to_page),
        )))
    }

    /// La recomendación en esa posición, si existe.
    #[must_use]
    pub fn get(&self, index: RecommendationIndex) -> Option<RecommendedPage> {
        self.0.as_slice().get(index.get()).copied()
    }

    /// Cuántas hay.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.0.len()
    }

    /// Si no hay ninguna.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Lo que se lee de cada recomendación del LCU. Todo es opcional: a una recomendación le falta un
/// campo (o viene en `null`) y se descarta sola, sin tirar las demás. Un campo de otro tipo sí
/// es un error de toda la respuesta (como con el carrusel de skins).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LcuRecommendedPage {
    #[serde(default)]
    primary_perk_style_id: Option<i64>,
    #[serde(default)]
    secondary_perk_style_id: Option<i64>,
    #[serde(default)]
    perks: Option<Vec<LcuPerk>>,
    #[serde(default)]
    summoner_spell_ids: Option<Vec<i64>>,
}

/// De cada runa, solo el id.
#[derive(Deserialize)]
struct LcuPerk {
    #[serde(default)]
    id: Option<i64>,
}

impl LcuRecommendedPage {
    /// La recomendación, si es una página válida. Los hechizos se suman solo si son dos y
    /// distintos.
    fn to_page(&self) -> Option<RecommendedPage> {
        let primary = id_of(self.primary_perk_style_id)?;
        let sub = id_of(self.secondary_perk_style_id)?;
        let runes = RunePage::from_ids(primary, sub, self.perk_ids()?).ok()?;
        Some(RecommendedPage {
            runes,
            spells: self.spells(),
        })
    }

    fn perk_ids(&self) -> Option<[u32; PERK_COUNT]> {
        let perks = self.perks.as_deref()?;
        if perks.len() != PERK_COUNT {
            return None;
        }
        let mut ids = [0; PERK_COUNT];
        for (slot, perk) in ids.iter_mut().zip(perks) {
            *slot = id_of(perk.id)?;
        }
        Some(ids)
    }

    fn spells(&self) -> Option<SummonerSpells> {
        match self.summoner_spell_ids.as_deref() {
            Some(&[first, second]) => {
                SummonerSpells::from_ids(id_of(Some(first))?, id_of(Some(second))?).ok()
            }
            _ => None,
        }
    }
}

fn id_of(raw: Option<i64>) -> Option<u32> {
    raw.and_then(|id| u32::try_from(id).ok())
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use serde_json::{Value, json};

    use super::{
        MAX_RECOMMENDATIONS, MapId, RecommendationIndex, RecommendationKey, RecommendedRunes,
    };
    use crate::champ_select::Position;
    use crate::champion_id::ChampionId;

    /// Una recomendación con la forma del LCU (solo lo que se lee y algo de texto).
    fn lcu_page(perks: &[i64], spells: &[i64]) -> Value {
        json!({
            "isDefaultPosition": true,
            "keystone": { "id": perks.first(), "name": "Pies veloces" },
            "perks": perks.iter().map(|id| json!({ "id": id, "longDesc": "..." })).collect::<Vec<_>>(),
            "position": "BOTTOM",
            "primaryPerkStyleId": 8000,
            "secondaryPerkStyleId": 8200,
            "summonerSpellIds": spells,
        })
    }

    const PERKS: [i64; 9] = [8021, 8009, 9103, 8014, 8234, 8236, 5008, 5008, 5001];

    fn parse(pages: &[Value]) -> RecommendedRunes {
        RecommendedRunes::from_lcu(&serde_json::to_vec(pages).unwrap()).unwrap()
    }

    fn index(raw: i64) -> RecommendationIndex {
        RecommendationIndex::from_command(raw).unwrap()
    }

    #[test]
    fn lee_estilos_runas_y_hechizos_y_descarta_los_textos() {
        let runes = parse(&[lcu_page(&PERKS, &[21, 4])]);

        assert_eq!(
            serde_json::to_value(runes).unwrap(),
            json!([{
                "primaryStyleId": 8000,
                "subStyleId": 8200,
                "selectedPerkIds": PERKS,
                "spells": { "spell1Id": 21, "spell2Id": 4 },
            }])
        );
    }

    #[test]
    fn una_recomendacion_con_runas_invalidas_se_descarta_y_las_demas_quedan() {
        let repeated = [8021, 8021, 9103, 8014, 8234, 8236, 5008, 5008, 5001];

        let runes = parse(&[
            lcu_page(&PERKS[..8], &[21, 4]),
            lcu_page(&repeated, &[21, 4]),
            json!({ "perks": null, "summonerSpellIds": null }),
            lcu_page(&PERKS, &[21, 4]),
        ]);

        assert_eq!(runes.len(), 1);
        assert_eq!(
            runes.get(index(0)).unwrap().runes().selected_perk_ids(),
            &[8021, 8009, 9103, 8014, 8234, 8236, 5008, 5008, 5001]
        );
    }

    #[test]
    fn sin_dos_hechizos_distintos_la_recomendacion_queda_sin_hechizos() {
        let runes = parse(&[
            lcu_page(&PERKS, &[]),
            lcu_page(&PERKS, &[4, 4]),
            lcu_page(&PERKS, &[4]),
        ]);

        assert_eq!(runes.len(), 3);
        for raw in 0..3 {
            assert_eq!(runes.get(index(raw)).unwrap().spells(), None, "{raw}");
        }
    }

    #[test]
    fn se_queda_con_las_primeras_tres() {
        let runes = parse(&vec![lcu_page(&PERKS, &[21, 4]); 5]);

        assert_eq!(runes.len(), MAX_RECOMMENDATIONS);
    }

    #[test]
    fn una_lista_vacia_es_sin_recomendaciones_y_otra_cosa_es_un_error() {
        assert!(RecommendedRunes::from_lcu(b"[]").unwrap().is_empty());
        assert!(RecommendedRunes::from_lcu(b"{}").is_err());
        assert!(RecommendedRunes::from_lcu(b"[7]").is_err());
        assert!(RecommendedRunes::from_lcu(br#"[{"primaryPerkStyleId": "8000"}]"#).is_err());
    }

    #[test]
    fn el_indice_va_de_0_a_2() {
        for raw in [-1, 3, 255, 256] {
            assert_eq!(RecommendationIndex::from_command(raw), None, "{raw}");
        }
        assert_eq!(index(2).get(), 2);
        assert_eq!(parse(&[lcu_page(&PERKS, &[])]).get(index(1)), None);
    }

    #[test]
    fn la_posicion_va_en_mayusculas_y_sin_posicion_es_none() {
        let key = |position| RecommendationKey {
            champion: ChampionId::from_lcu(80).unwrap(),
            position,
            map: MapId::SUMMONERS_RIFT,
        };

        assert_eq!(key(Some(Position::Utility)).position_segment(), "UTILITY");
        assert_eq!(key(Some(Position::Middle)).position_segment(), "MIDDLE");
        assert_eq!(key(None).position_segment(), "NONE");
    }

    #[test]
    fn se_lee_de_vuelta_igual_y_rechaza_una_pagina_invalida() {
        let runes = parse(&[lcu_page(&PERKS, &[21, 4]), lcu_page(&PERKS, &[])]);
        let json = serde_json::to_string(&runes).unwrap();

        let back: RecommendedRunes = serde_json::from_str(&json).unwrap();
        let bad = json.replace("8200", "8000");

        assert_eq!(back, runes);
        assert!(serde_json::from_str::<RecommendedRunes>(&bad).is_err());
    }

    proptest! {
        #[test]
        fn cualquier_recomendacion_se_lee_sin_romper(
            styles in (any::<i64>(), any::<i64>()),
            perks in proptest::collection::vec(any::<i64>(), 0..12),
            spells in proptest::collection::vec(any::<i64>(), 0..4),
            count in 0_usize..6,
        ) {
            let page = json!({
                "primaryPerkStyleId": styles.0,
                "secondaryPerkStyleId": styles.1,
                "perks": perks.iter().map(|id| json!({ "id": id })).collect::<Vec<_>>(),
                "summonerSpellIds": spells,
            });
            let raw = serde_json::to_vec(&vec![page; count]).unwrap();

            let runes = RecommendedRunes::from_lcu(&raw).unwrap();

            prop_assert!(runes.len() <= MAX_RECOMMENDATIONS);
            for slot in 0..runes.len() {
                let page = runes.get(RecommendationIndex(u8::try_from(slot).unwrap())).unwrap();
                prop_assert_ne!(page.runes().primary_style_id(), page.runes().sub_style_id());
            }
        }

        #[test]
        fn cualquier_texto_se_lee_sin_romper(raw in proptest::collection::vec(any::<u8>(), 0..256)) {
            let _ = RecommendedRunes::from_lcu(&raw);
        }
    }
}
