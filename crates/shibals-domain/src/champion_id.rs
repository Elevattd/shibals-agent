//! El id de un campeón (el `key` de Data Dragon, el mismo número que usa el LCU).

use serde::{Deserialize, Serialize};

/// Id de un campeón: entero de 1 a 65 535 (hoy llegan a ~950). El `0` del LCU ("ninguno") no es
/// un campeón: se representa con `Option::None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "u16", into = "u16")]
pub struct ChampionId(u16);

impl ChampionId {
    /// Lee un id del LCU o del server: `None` si es 0, negativo o no entra en un `u16`.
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

impl Default for ChampionId {
    /// Solo para llenar listas acotadas vacías; nunca se publica un `ChampionId` por defecto.
    fn default() -> Self {
        Self(1)
    }
}

impl TryFrom<u16> for ChampionId {
    type Error = &'static str;

    fn try_from(raw: u16) -> Result<Self, Self::Error> {
        Self::from_lcu(i64::from(raw)).ok_or("el id de campeón no puede ser 0")
    }
}

impl From<ChampionId> for u16 {
    fn from(id: ChampionId) -> Self {
        id.0
    }
}

#[cfg(test)]
mod tests {
    use super::ChampionId;

    #[test]
    fn el_cero_negativos_y_los_enormes_no_son_campeones() {
        for raw in [0, -1, 70_000] {
            assert_eq!(ChampionId::from_lcu(raw), None, "{raw}");
        }
        assert_eq!(ChampionId::from_lcu(103).map(ChampionId::get), Some(103));
    }

    #[test]
    fn se_escribe_como_numero_y_rechaza_el_cero_al_leer() {
        let ahri = ChampionId::from_lcu(103).unwrap();

        assert_eq!(serde_json::to_string(&ahri).unwrap(), "103");
        assert!(serde_json::from_str::<ChampionId>("0").is_err());
    }
}
