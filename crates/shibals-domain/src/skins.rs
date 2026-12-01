//! Skins y chromas desbloqueados del campeón del jugador: el parser del carrusel del
//! LCU (`GET /lol-champ-select/v1/skin-carousel-skins`) y el `mySkins` del mensaje `state`.
//!
//! Puro: sin E/S. La lista es de tamaño fijo y `Copy`, como el resto de la champ select,
//! y chica (~1,7 kB): por dentro guarda el campeón una vez y los números de
//! las skins y los chromas en dos listas planas, y en el JSON sale anidada (`[{ id, chromas: [{ id, colors }] }]`). Del carrusel se leen solo ids,
//! si está desbloqueada y los colores: nombres, rutas de imágenes y fechas de compra **ni se
//! leen**.

use serde::de::Error as _;
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::bounded_list::BoundedList;

/// Skins desbloqueadas de un campeón como máximo (los campeones con más skins hoy no pasan de
/// ~45). Lo mismo acepta el server.
pub const MAX_OWNED_SKINS: usize = 64;

/// Chromas desbloqueados de un campeón como máximo, sumando todas sus skins (en el cliente real, 28
/// de Jhin). Lo mismo acepta el server.
pub const MAX_OWNED_CHROMAS: usize = 128;

/// El LCU arma el id de una skin como `campeón × 1000 + número`.
const SKINS_PER_CHAMPION: u32 = 1000;

/// Colores de un chroma (el LCU manda dos: los del circulito).
pub const MAX_CHROMA_COLORS: usize = 2;

/// Tope de un id de skin: `campeón × 1000 + número`, con campeones hasta 99 999 (como el server).
const MAX_SKIN_ID: u32 = 99_999_999;

/// Id de una skin o de un chroma (los dos se eligen igual: `selectedSkinId`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct SkinId(u32);

impl SkinId {
    /// Lee un id del LCU o del server: `None` si es 0, negativo o pasa del tope.
    #[must_use]
    pub fn from_lcu(raw: i64) -> Option<Self> {
        u32::try_from(raw)
            .ok()
            .filter(|id| (1..=MAX_SKIN_ID).contains(id))
            .map(Self)
    }

    /// El número.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl Default for SkinId {
    /// Solo para llenar listas acotadas vacías; nunca se publica un `SkinId` por defecto.
    fn default() -> Self {
        Self(1)
    }
}

impl TryFrom<u32> for SkinId {
    type Error = &'static str;

    fn try_from(raw: u32) -> Result<Self, Self::Error> {
        Self::from_lcu(i64::from(raw)).ok_or("el id de skin no es válido")
    }
}

impl From<SkinId> for u32 {
    fn from(id: SkinId) -> Self {
        id.0
    }
}

/// Un color de un chroma (`#RRGGBB`), guardado como número.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChromaColor(u32);

impl ChromaColor {
    /// Lee `#RRGGBB` (mayúsculas o minúsculas); cualquier otra cosa es `None`.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        let hex = raw.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(hex, 16).ok().map(Self)
    }
}

impl Serialize for ChromaColor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&format_args!("#{:06X}", self.0))
    }
}

impl<'de> Deserialize<'de> for ChromaColor {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = std::borrow::Cow::<'de, str>::deserialize(deserializer)?;
        Self::parse(&raw).ok_or_else(|| D::Error::custom("el color no es #RRGGBB"))
    }
}

/// Un chroma desbloqueado. Ocupa 12 bytes: la lista de 128 entra en ~1,5 kB.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct OwnedChroma {
    /// Hasta dos colores; valen los primeros `color_count`.
    colors: [ChromaColor; MAX_CHROMA_COLORS],
    /// Número dentro del campeón (`id % 1000`).
    number: u16,
    /// Posición de su skin en la lista de skins.
    skin: u8,
    /// Cuántos colores valen.
    color_count: u8,
}

impl OwnedChroma {
    fn colors(&self) -> &[ChromaColor] {
        self.colors
            .get(..usize::from(self.color_count))
            .unwrap_or(&[])
    }
}

/// Skins y chromas desbloqueados del campeón confirmado del jugador, en el orden del carrusel:
/// el `mySkins` de la champ select.
///
/// Todo el carrusel es de un campeón, así que guarda el campeón una vez y de cada skin o chroma
/// solo su número (`id = campeón × 1000 + número`). Un id de otro campeón se descarta.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct MySkins {
    /// Campeón de todas las skins (0 sin skins).
    champion: u32,
    /// Números de las skins, en orden.
    skins: BoundedList<u16, MAX_OWNED_SKINS>,
    /// Chromas de todas las skins.
    chromas: BoundedList<OwnedChroma, MAX_OWNED_CHROMAS>,
}

/// Campeón y número de un id de skin.
fn split(id: SkinId) -> Option<(u32, u16)> {
    let champion = id.get().checked_div(SKINS_PER_CHAMPION)?;
    let number = u16::try_from(id.get().checked_rem(SKINS_PER_CHAMPION)?).ok()?;
    Some((champion, number))
}

impl MySkins {
    /// Sin skins (antes de confirmar el campeón).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Lee el carrusel del LCU y se queda con lo desbloqueado: las skins con `unlocked` y sin
    /// `disabled`, y de cada una sus chromas desbloqueados. Lo que pasa de los topes se descarta.
    ///
    /// Con el cliente real (30/11/2026) los chromas llegan en `childSkins` y `chromas` viene
    /// vacío: se leen los dos, por si un parche vuelve a usar `chromas`.
    ///
    /// # Errors
    ///
    /// El error de `serde_json` si no es una lista de skins.
    pub fn from_carousel(raw: &[u8]) -> Result<Self, serde_json::Error> {
        let carousel: Vec<LcuCarouselSkin<'_>> = serde_json::from_slice(raw)?;
        let mut owned = Self::new();
        for skin in carousel.iter().filter(|skin| skin.is_selectable()) {
            let Some(index) = SkinId::from_lcu(skin.id).and_then(|id| owned.push_skin(id)) else {
                continue;
            };
            let chromas = skin.child_skins.iter().chain(&skin.chromas);
            for chroma in chromas.filter(|chroma| chroma.is_selectable()) {
                let colors = chroma
                    .colors
                    .iter()
                    .filter_map(|color| ChromaColor::parse(color));
                if let Some(id) = SkinId::from_lcu(chroma.id) {
                    // Si no entra o es de otro campeón, se descarta (las skins siguen).
                    let _ = owned.push_chroma(index, id, colors);
                }
            }
        }
        Ok(owned)
    }

    /// Si la skin o el chroma está desbloqueado.
    #[must_use]
    pub fn contains(&self, id: SkinId) -> bool {
        let Some((champion, number)) = split(id) else {
            return false;
        };
        !self.is_empty()
            && champion == self.champion
            && (self.skins.contains(&number)
                || self
                    .chromas
                    .as_slice()
                    .iter()
                    .any(|chroma| chroma.number == number))
    }

    /// Si no hay ninguna skin.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.skins.is_empty()
    }

    /// Cuántas skins hay (sin contar los chromas).
    #[must_use]
    pub const fn skin_count(&self) -> usize {
        self.skins.len()
    }

    /// Cuántos chromas hay, sumando todas las skins.
    #[must_use]
    pub const fn chroma_count(&self) -> usize {
        self.chromas.len()
    }

    /// Suma una skin y devuelve su posición; `None` si no entra o es de otro campeón.
    fn push_skin(&mut self, id: SkinId) -> Option<u8> {
        let number = self.number_of(id)?;
        let index = u8::try_from(self.skins.len()).ok()?;
        self.skins.push(number).ok()?;
        Some(index)
    }

    /// Suma un chroma de la skin en `skin`; `None` si no entra o es de otro campeón.
    fn push_chroma(
        &mut self,
        skin: u8,
        id: SkinId,
        colors: impl Iterator<Item = ChromaColor>,
    ) -> Option<()> {
        let number = self.number_of(id)?;
        let mut chroma = OwnedChroma {
            number,
            skin,
            ..OwnedChroma::default()
        };
        for (slot, color) in chroma.colors.iter_mut().zip(colors) {
            *slot = color;
            chroma.color_count = chroma.color_count.saturating_add(1);
        }
        self.chromas.push(chroma).ok()
    }

    /// El número de un id, si es del campeón de la lista (el primero fija el campeón).
    fn number_of(&mut self, id: SkinId) -> Option<u16> {
        let (champion, number) = split(id)?;
        if self.is_empty() {
            self.champion = champion;
        }
        (champion == self.champion).then_some(number)
    }

    /// El id de un número de este campeón.
    fn id_of(&self, number: u16) -> Option<SkinId> {
        self.champion
            .checked_mul(SKINS_PER_CHAMPION)?
            .checked_add(u32::from(number))
            .and_then(|id| SkinId::try_from(id).ok())
    }
}

impl std::fmt::Debug for MySkins {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MySkins")
            .field("champion", &self.champion)
            .field("skins", &self.skins.len())
            .field("chromas", &self.chromas.len())
            .finish()
    }
}

/// Una skin en el JSON: `{ id, chromas: [{ id, colors }] }`.
struct SkinView<'a> {
    owned: &'a MySkins,
    index: u8,
    id: SkinId,
}

impl Serialize for SkinView<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut skin = serializer.serialize_struct("Skin", 2)?;
        skin.serialize_field("id", &self.id)?;
        skin.serialize_field("chromas", &ChromasView(self))?;
        skin.end()
    }
}

/// Los chromas de una skin en el JSON.
struct ChromasView<'a, 'b>(&'b SkinView<'a>);

impl Serialize for ChromasView<'_, '_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let owned = self.0.owned;
        serializer.collect_seq(
            owned
                .chromas
                .as_slice()
                .iter()
                .filter(|chroma| chroma.skin == self.0.index)
                .filter_map(|chroma| {
                    owned.id_of(chroma.number).map(|id| WireChroma {
                        id,
                        colors: chroma.colors(),
                    })
                }),
        )
    }
}

impl Serialize for MySkins {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.skins.as_slice().iter().zip(0..=u8::MAX).filter_map(
            |(number, index)| {
                self.id_of(*number).map(|id| SkinView {
                    owned: self,
                    index,
                    id,
                })
            },
        ))
    }
}

/// Un chroma tal como sale en el JSON.
#[derive(Serialize)]
struct WireChroma<'a> {
    id: SkinId,
    colors: &'a [ChromaColor],
}

/// Un chroma tal como se lee del JSON (el ejemplo del contrato).
#[derive(Deserialize)]
struct WireChromaIn {
    id: SkinId,
    colors: Vec<ChromaColor>,
}

/// Una skin tal como se lee del JSON (el ejemplo del contrato).
#[derive(Deserialize)]
struct WireSkin {
    id: SkinId,
    chromas: Vec<WireChromaIn>,
}

impl<'de> Deserialize<'de> for MySkins {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = Vec::<WireSkin>::deserialize(deserializer)?;
        let mut owned = Self::new();
        for skin in wire {
            let index = owned
                .push_skin(skin.id)
                .ok_or_else(|| D::Error::custom("demasiadas skins o de otro campeón"))?;
            for chroma in skin.chromas {
                if chroma.colors.len() > MAX_CHROMA_COLORS {
                    return Err(D::Error::custom("demasiados colores"));
                }
                owned
                    .push_chroma(index, chroma.id, chroma.colors.into_iter())
                    .ok_or_else(|| D::Error::custom("demasiados chromas o de otro campeón"))?;
            }
        }
        Ok(owned)
    }
}

/// Una skin del carrusel del LCU: solo lo que decide si se puede elegir y sus chromas.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct LcuCarouselSkin<'a> {
    id: i64,
    unlocked: bool,
    disabled: bool,
    /// Chromas (y etapas de skins con niveles) del cliente real.
    #[serde(borrow)]
    child_skins: Vec<LcuCarouselChroma<'a>>,
    /// Donde la comunidad documenta los chromas; hoy llega vacío.
    #[serde(borrow)]
    chromas: Vec<LcuCarouselChroma<'a>>,
}

impl LcuCarouselSkin<'_> {
    const fn is_selectable(&self) -> bool {
        self.unlocked && !self.disabled
    }
}

/// Un chroma del carrusel del LCU.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct LcuCarouselChroma<'a> {
    id: i64,
    unlocked: bool,
    disabled: bool,
    #[serde(borrow)]
    colors: Vec<&'a str>,
}

impl LcuCarouselChroma<'_> {
    const fn is_selectable(&self) -> bool {
        self.unlocked && !self.disabled
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::{ChromaColor, MAX_OWNED_CHROMAS, MAX_OWNED_SKINS, MySkins, SkinId};

    fn id(raw: i64) -> SkinId {
        SkinId::from_lcu(raw).unwrap()
    }

    #[test]
    fn se_queda_con_las_desbloqueadas_y_sus_chromas_desbloqueados() {
        let skins = MySkins::from_carousel(
            br##"[
            {"id": 202000, "name": "Jhin", "unlocked": true, "isBase": true, "chromas": []},
            {"id": 202001, "unlocked": true, "childSkins": [
                {"id": 202002, "unlocked": true, "colors": ["#2E38C4", "#c8003f"]},
                {"id": 202003, "unlocked": false, "colors": ["#000000", "#000000"]}
            ]},
            {"id": 202005, "unlocked": false, "childSkins": [{"id": 202006, "unlocked": true}]},
            {"id": 202007, "unlocked": true, "disabled": true}
        ]"##,
        )
        .unwrap();

        assert_eq!(
            serde_json::to_string(&skins).unwrap(),
            r##"[{"id":202000,"chromas":[]},{"id":202001,"chromas":[{"id":202002,"colors":["#2E38C4","#C8003F"]}]}]"##
        );
        assert!(skins.contains(id(202_002)));
        for locked in [202_003, 202_005, 202_006, 202_007] {
            assert!(!skins.contains(id(locked)), "{locked}");
        }
    }

    #[test]
    fn una_skin_de_otro_campeon_se_descarta() {
        let skins = MySkins::from_carousel(
            br#"[{"id": 202000, "unlocked": true}, {"id": 103001, "unlocked": true}]"#,
        )
        .unwrap();

        assert_eq!(skins.skin_count(), 1);
        assert!(!skins.contains(id(103_001)));
        assert!(!MySkins::new().contains(id(1)));
    }

    #[test]
    fn un_color_que_no_es_rrggbb_se_descarta() {
        for raw in ["#12345", "123456", "#GG0000", "#1234567", ""] {
            assert_eq!(ChromaColor::parse(raw), None, "{raw}");
        }
        assert_eq!(
            ChromaColor::parse("#a1b2C3"),
            Some(ChromaColor(0x00A1_B2C3))
        );
    }

    #[test]
    fn el_json_se_vuelve_a_leer_igual() {
        let raw = r##"[{"id":222000,"chromas":[]},{"id":222015,"chromas":[{"id":222016,"colors":["#D1D1D1"]}]}]"##;

        let skins: MySkins = serde_json::from_str(raw).unwrap();

        assert_eq!(serde_json::to_string(&skins).unwrap(), raw);
    }

    #[test]
    fn ocupa_poco_en_el_stack() {
        assert!(std::mem::size_of::<MySkins>() <= 1_800);
    }

    #[test]
    fn un_id_invalido_no_es_una_skin() {
        for raw in [0, -1, 100_000_000, i64::MAX] {
            assert_eq!(SkinId::from_lcu(raw), None, "{raw}");
        }
    }

    #[test]
    fn algo_que_no_es_una_lista_es_un_error() {
        assert!(MySkins::from_carousel(br#"{"id": 1}"#).is_err());
        assert!(MySkins::from_carousel(b"").is_err());
    }

    proptest! {
        #[test]
        fn ningun_carrusel_al_azar_lo_hace_entrar_en_panico(
            raw in proptest::collection::vec(any::<u8>(), 0..2048)
        ) {
            let _ = MySkins::from_carousel(&raw);
        }

        #[test]
        fn solo_salen_las_desbloqueadas_y_nunca_pasa_de_los_topes(
            skins in proptest::collection::vec((0u32..500, any::<bool>(), any::<bool>()), 0..200)
        ) {
            let carousel: Vec<_> = skins
                .iter()
                .map(|(number, unlocked, disabled)| serde_json::json!({
                    "id": 202_000_u32.saturating_add(*number), "unlocked": unlocked, "disabled": disabled,
                    "childSkins": [{"id": 202_500_u32.saturating_add(*number), "unlocked": true, "colors": ["#FFFFFF"]}],
                }))
                .collect();
            let raw = serde_json::to_vec(&carousel).unwrap();

            let owned = MySkins::from_carousel(&raw).unwrap();

            prop_assert!(owned.skin_count() <= MAX_OWNED_SKINS);
            prop_assert!(owned.chroma_count() <= MAX_OWNED_CHROMAS);
            for (number, _, _) in &skins {
                let also_owned = skins
                    .iter()
                    .any(|(other, ok, off)| other == number && *ok && !off);
                if !also_owned {
                    prop_assert!(!owned.contains(id(i64::from(202_000_u32.saturating_add(*number)))));
                    prop_assert!(!owned.contains(id(i64::from(202_500_u32.saturating_add(*number)))));
                }
            }
        }
    }
}
