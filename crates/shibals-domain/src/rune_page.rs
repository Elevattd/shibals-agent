//! Hechizos de invocador y página de runas que manda el celular: su forma, su
//! validación y en qué página del cliente se escriben.
//!
//! El agente valida solo la **forma** (cuántos ids, estilos distintos, runas sin repetir); el
//! cliente de LoL valida el resto (que cada runa sea de su fila) y, si rechaza, el error vuelve
//! al celular.

use serde_json::Value;
use thiserror::Error;

/// Runas de la rama principal: la clave y una por cada una de las otras tres filas.
pub const PRIMARY_PERKS: usize = 4;
/// Runas de la rama secundaria: dos de sus tres filas.
pub const SECONDARY_PERKS: usize = 2;
/// Fragmentos (stat shards): uno por fila, y se pueden repetir entre filas.
pub const STAT_SHARDS: usize = 3;
/// Ids de `selectedPerkIds`, en el orden del LCU: principales, secundarias y fragmentos.
pub const PERK_COUNT: usize = PRIMARY_PERKS + SECONDARY_PERKS + STAT_SHARDS;

/// Runas (sin los fragmentos), que no se pueden repetir.
const RUNE_COUNT: usize = PRIMARY_PERKS + SECONDARY_PERKS;

/// Nombre de la única página que escribe el agente: si existe la edita, si no la crea, y nunca
/// toca otra.
pub const RUNE_PAGE_NAME: &str = "Shibals";

/// Tope de un id que se acepta (estilo, runa o hechizo). Los de Riot hoy no pasan de 9 923; el
/// resto es holgura para los que vengan.
const MAX_ID: u64 = 99_999;

/// Por qué una página de runas o un par de hechizos no tiene la forma esperada.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum SelectionError {
    /// Falta un id o no es un entero positivo con tope.
    #[error("falta un id válido")]
    InvalidId,
    /// `selectedPerkIds` no tiene 9 ids.
    #[error("la página tiene que tener 9 runas")]
    WrongPerkCount,
    /// La rama principal y la secundaria son la misma.
    #[error("la rama secundaria tiene que ser distinta de la principal")]
    SameStyle,
    /// Una runa está repetida (los fragmentos sí se pueden repetir).
    #[error("hay una runa repetida")]
    RepeatedRune,
    /// Los dos hechizos son el mismo.
    #[error("los dos hechizos tienen que ser distintos")]
    SameSpell,
}

/// Los dos hechizos de invocador (`spell1Id` va en la D, `spell2Id` en la F).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SummonerSpells {
    spell1_id: u32,
    spell2_id: u32,
}

impl SummonerSpells {
    /// Lee `{ spell1Id, spell2Id }` de un comando.
    ///
    /// # Errors
    ///
    /// [`SelectionError::InvalidId`] si falta un id, o [`SelectionError::SameSpell`] si son el
    /// mismo.
    pub fn parse(raw: &Value) -> Result<Self, SelectionError> {
        Self::from_ids(id_field(raw, "spell1Id")?, id_field(raw, "spell2Id")?)
    }

    /// Arma el par con dos ids ya leídos (por ejemplo, los sugeridos por el cliente de LoL en
    /// sus runas recomendadas).
    ///
    /// # Errors
    ///
    /// [`SelectionError::InvalidId`] si un id es 0 o pasa del tope, o
    /// [`SelectionError::SameSpell`] si son el mismo.
    pub fn from_ids(spell1_id: u32, spell2_id: u32) -> Result<Self, SelectionError> {
        let spell1_id = checked_id(spell1_id)?;
        let spell2_id = checked_id(spell2_id)?;
        if spell1_id == spell2_id {
            return Err(SelectionError::SameSpell);
        }
        Ok(Self {
            spell1_id,
            spell2_id,
        })
    }

    /// El hechizo de la D.
    #[must_use]
    pub const fn spell1_id(&self) -> u32 {
        self.spell1_id
    }

    /// El hechizo de la F.
    #[must_use]
    pub const fn spell2_id(&self) -> u32 {
        self.spell2_id
    }
}

/// Una página de runas ya validada en su forma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunePage {
    primary_style_id: u32,
    sub_style_id: u32,
    selected_perk_ids: [u32; PERK_COUNT],
}

impl RunePage {
    /// Lee `{ primaryStyleId, subStyleId, selectedPerkIds }` de un comando.
    ///
    /// # Errors
    ///
    /// [`SelectionError`] si falta un id, no hay 9 runas, las ramas son la misma o se repite
    /// una runa.
    pub fn parse(raw: &Value) -> Result<Self, SelectionError> {
        let primary_style_id = id_field(raw, "primaryStyleId")?;
        let sub_style_id = id_field(raw, "subStyleId")?;
        if primary_style_id == sub_style_id {
            return Err(SelectionError::SameStyle);
        }
        let selected_perk_ids = perk_ids(raw.get("selectedPerkIds"))?;
        Self::from_ids(primary_style_id, sub_style_id, selected_perk_ids)
    }

    /// Arma la página con ids ya leídos (por ejemplo, una recomendada por el cliente de
    /// LoL) y la valida igual que a la del celular.
    ///
    /// # Errors
    ///
    /// [`SelectionError`] si un id es 0 o pasa del tope, las ramas son la misma o se repite una
    /// runa.
    pub fn from_ids(
        primary_style_id: u32,
        sub_style_id: u32,
        selected_perk_ids: [u32; PERK_COUNT],
    ) -> Result<Self, SelectionError> {
        let primary_style_id = checked_id(primary_style_id)?;
        let sub_style_id = checked_id(sub_style_id)?;
        if primary_style_id == sub_style_id {
            return Err(SelectionError::SameStyle);
        }
        for perk in selected_perk_ids {
            checked_id(perk)?;
        }
        if has_repeated_rune(&selected_perk_ids) {
            return Err(SelectionError::RepeatedRune);
        }
        Ok(Self {
            primary_style_id,
            sub_style_id,
            selected_perk_ids,
        })
    }

    /// La rama principal (por ejemplo, 8000 = Precisión).
    #[must_use]
    pub const fn primary_style_id(&self) -> u32 {
        self.primary_style_id
    }

    /// La rama secundaria.
    #[must_use]
    pub const fn sub_style_id(&self) -> u32 {
        self.sub_style_id
    }

    /// Las 9 runas, en el orden del LCU.
    #[must_use]
    pub const fn selected_perk_ids(&self) -> &[u32; PERK_COUNT] {
        &self.selected_perk_ids
    }
}

/// Una página de runas del cliente, con lo justo para decidir dónde escribir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunePageSlot {
    /// El id del LCU.
    pub id: u64,
    /// El nombre que ve el jugador.
    pub name: String,
    /// Si se puede editar (las de Riot, por ejemplo las recomendadas, no).
    pub is_editable: bool,
}

/// La página propia del agente ("Shibals"), si existe y se puede editar. Cualquier otra página
/// es del jugador y no se toca.
#[must_use]
pub fn own_page_id(pages: &[RunePageSlot]) -> Option<u64> {
    pages
        .iter()
        .find(|page| page.is_editable && page.name == RUNE_PAGE_NAME)
        .map(|page| page.id)
}

impl Default for RunePage {
    /// Solo para llenar listas acotadas vacías (las recomendadas); nunca se escribe una
    /// página por defecto en el cliente.
    fn default() -> Self {
        Self {
            primary_style_id: 0,
            sub_style_id: 0,
            selected_perk_ids: [0; PERK_COUNT],
        }
    }
}

/// Un id con el mismo tope que los que llegan del celular.
fn checked_id(id: u32) -> Result<u32, SelectionError> {
    if (1..=MAX_ID).contains(&u64::from(id)) {
        Ok(id)
    } else {
        Err(SelectionError::InvalidId)
    }
}

fn id_field(raw: &Value, field: &str) -> Result<u32, SelectionError> {
    id_value(raw.get(field))
}

fn id_value(value: Option<&Value>) -> Result<u32, SelectionError> {
    value
        .and_then(Value::as_u64)
        .filter(|id| (1..=MAX_ID).contains(id))
        .and_then(|id| u32::try_from(id).ok())
        .ok_or(SelectionError::InvalidId)
}

fn perk_ids(value: Option<&Value>) -> Result<[u32; PERK_COUNT], SelectionError> {
    let list = value
        .and_then(Value::as_array)
        .ok_or(SelectionError::WrongPerkCount)?;
    if list.len() != PERK_COUNT {
        return Err(SelectionError::WrongPerkCount);
    }
    let mut ids = [0; PERK_COUNT];
    for (slot, raw) in ids.iter_mut().zip(list) {
        *slot = id_value(Some(raw))?;
    }
    Ok(ids)
}

fn has_repeated_rune(perks: &[u32; PERK_COUNT]) -> bool {
    let runes = perks.iter().take(RUNE_COUNT);
    runes.clone().enumerate().any(|(index, rune)| {
        runes
            .clone()
            .skip(index.saturating_add(1))
            .any(|other| other == rune)
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use serde_json::{Value, json};

    use super::{
        RUNE_PAGE_NAME, RunePage, RunePageSlot, SelectionError, SummonerSpells, own_page_id,
    };

    /// Precisión + Inspiración, como una real (con un fragmento repetido).
    fn valid_page() -> Value {
        json!({
            "primaryStyleId": 8000,
            "subStyleId": 8300,
            "selectedPerkIds": [8005, 9111, 9104, 8014, 8347, 8304, 5008, 5008, 5001],
        })
    }

    fn slot(id: u64, name: &str, is_editable: bool) -> RunePageSlot {
        RunePageSlot {
            id,
            name: name.to_owned(),
            is_editable,
        }
    }

    #[test]
    fn lee_una_pagina_valida_con_un_fragmento_repetido() {
        let page = RunePage::parse(&valid_page());

        let Ok(page) = page else {
            panic!("tenía que ser válida: {page:?}");
        };
        assert_eq!(page.primary_style_id(), 8000);
        assert_eq!(page.sub_style_id(), 8300);
        assert_eq!(
            page.selected_perk_ids(),
            &[8005, 9111, 9104, 8014, 8347, 8304, 5008, 5008, 5001]
        );
    }

    #[test]
    fn rechaza_una_pagina_con_8_runas() {
        let mut raw = valid_page();
        raw["selectedPerkIds"] = json!([8005, 9111, 9104, 8014, 8347, 8304, 5008, 5008]);

        assert_eq!(RunePage::parse(&raw), Err(SelectionError::WrongPerkCount));
    }

    #[test]
    fn rechaza_la_misma_rama_dos_veces() {
        let mut raw = valid_page();
        raw["subStyleId"] = json!(8000);

        assert_eq!(RunePage::parse(&raw), Err(SelectionError::SameStyle));
    }

    #[test]
    fn rechaza_una_runa_repetida() {
        let mut raw = valid_page();
        raw["selectedPerkIds"] = json!([8005, 9111, 9104, 8014, 8347, 8347, 5008, 5008, 5001]);

        assert_eq!(RunePage::parse(&raw), Err(SelectionError::RepeatedRune));
    }

    #[test]
    fn rechaza_ids_que_no_son_enteros_positivos() {
        for bad in [
            json!(-1),
            json!(0),
            json!("8000"),
            json!(8000.5),
            json!(100_000),
        ] {
            let mut raw = valid_page();
            raw["primaryStyleId"] = bad.clone();

            assert_eq!(
                RunePage::parse(&raw),
                Err(SelectionError::InvalidId),
                "{bad}"
            );
        }
    }

    #[test]
    fn lee_dos_hechizos_distintos_y_rechaza_el_mismo_dos_veces() {
        let spells = SummonerSpells::parse(&json!({ "spell1Id": 4, "spell2Id": 14 }));
        let same = SummonerSpells::parse(&json!({ "spell1Id": 4, "spell2Id": 4 }));
        let missing = SummonerSpells::parse(&json!({ "spell1Id": 4 }));

        assert_eq!(
            spells.map(|spells| (spells.spell1_id(), spells.spell2_id())),
            Ok((4, 14))
        );
        assert_eq!(same, Err(SelectionError::SameSpell));
        assert_eq!(missing, Err(SelectionError::InvalidId));
    }

    #[test]
    fn la_pagina_propia_es_la_shibals_editable() {
        let pages = [
            slot(1, "Nocturne asesino", true),
            slot(2, RUNE_PAGE_NAME, false),
            slot(3, RUNE_PAGE_NAME, true),
        ];

        assert_eq!(own_page_id(&pages), Some(3));
    }

    #[test]
    fn sin_pagina_shibals_no_hay_pagina_propia() {
        let pages = [slot(1, "shibals", true), slot(2, "Shibals 2", true)];

        assert_eq!(own_page_id(&pages), None);
    }

    proptest! {
        #[test]
        fn cualquier_lista_de_ids_se_lee_sin_romper(
            styles in (any::<i64>(), any::<i64>()),
            perks in proptest::collection::vec(any::<i64>(), 0..12),
        ) {
            let raw = json!({
                "primaryStyleId": styles.0,
                "subStyleId": styles.1,
                "selectedPerkIds": perks,
                "spell1Id": styles.0,
                "spell2Id": styles.1,
            });

            let page = RunePage::parse(&raw);
            let _ = SummonerSpells::parse(&raw);

            if let Ok(page) = page {
                prop_assert_ne!(page.primary_style_id(), page.sub_style_id());
                prop_assert_eq!(page.selected_perk_ids().len(), 9);
            }
        }
    }
}
