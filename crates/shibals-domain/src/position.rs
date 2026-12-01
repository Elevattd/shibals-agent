//! Posiciones del lobby (`position-preferences` del LCU): las cinco líneas, `FILL` y
//! `UNSELECTED`, en mayúsculas como las usa el cliente.

use serde::{Deserialize, Serialize};

/// Una posición del lobby.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum LobbyPosition {
    /// Top.
    Top,
    /// Jungla.
    Jungle,
    /// Medio.
    Middle,
    /// Tirador.
    Bottom,
    /// Soporte.
    Utility,
    /// Cualquiera.
    Fill,
    /// Sin elegir.
    #[default]
    Unselected,
}

impl LobbyPosition {
    /// Interpreta la posición del LCU o de un comando; lo que no conoce es `None`.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "TOP" => Some(Self::Top),
            "JUNGLE" => Some(Self::Jungle),
            "MIDDLE" => Some(Self::Middle),
            "BOTTOM" => Some(Self::Bottom),
            "UTILITY" => Some(Self::Utility),
            "FILL" => Some(Self::Fill),
            "UNSELECTED" => Some(Self::Unselected),
            _ => None,
        }
    }

    /// La posición del LCU; lo que no conoce (o falta) queda sin elegir.
    #[must_use]
    pub fn from_lcu(raw: &str) -> Self {
        Self::parse(raw).unwrap_or(Self::Unselected)
    }

    /// El nombre del LCU.
    #[must_use]
    pub const fn as_lcu_str(self) -> &'static str {
        match self {
            Self::Top => "TOP",
            Self::Jungle => "JUNGLE",
            Self::Middle => "MIDDLE",
            Self::Bottom => "BOTTOM",
            Self::Utility => "UTILITY",
            Self::Fill => "FILL",
            Self::Unselected => "UNSELECTED",
        }
    }
}

/// Las dos líneas de un jugador, como las muestra el lobby (pueden estar sin elegir).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PositionPair {
    /// Primera línea.
    pub first: LobbyPosition,
    /// Segunda línea.
    pub second: LobbyPosition,
}

impl PositionPair {
    /// Si alcanzan para buscar partida: la primera elegida y la segunda también, salvo con
    /// `FILL` (el cliente no pide segunda).
    #[must_use]
    pub const fn is_complete(self) -> bool {
        match (self.first, self.second) {
            (LobbyPosition::Unselected, _) => false,
            (LobbyPosition::Fill, _) => true,
            (_, second) => !matches!(second, LobbyPosition::Unselected),
        }
    }
}

/// Las dos líneas que pide el celular, ya validadas: la primera elegida y distinta de la
/// segunda, salvo `FILL` (como en el cliente).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PositionChoice(PositionPair);

impl PositionChoice {
    /// Valida las dos líneas.
    #[must_use]
    pub fn new(first: LobbyPosition, second: LobbyPosition) -> Option<Self> {
        let valid =
            first != LobbyPosition::Unselected && (first == LobbyPosition::Fill || first != second);
        valid.then_some(Self(PositionPair { first, second }))
    }

    /// Las dos líneas.
    #[must_use]
    pub const fn pair(self) -> PositionPair {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::{LobbyPosition, PositionChoice, PositionPair};

    #[test]
    fn lee_las_posiciones_del_lcu_y_lo_desconocido_queda_sin_elegir() {
        assert_eq!(
            LobbyPosition::parse("UTILITY"),
            Some(LobbyPosition::Utility)
        );
        assert_eq!(LobbyPosition::parse("utility"), None);
        assert_eq!(
            LobbyPosition::from_lcu("SUPPORT"),
            LobbyPosition::Unselected
        );
        assert_eq!(LobbyPosition::Fill.as_lcu_str(), "FILL");
    }

    #[test]
    fn la_eleccion_pide_la_primera_y_dos_distintas_salvo_fill() {
        use LobbyPosition::{Fill, Middle, Top, Unselected};

        assert!(PositionChoice::new(Middle, Top).is_some());
        assert!(PositionChoice::new(Fill, Fill).is_some());
        assert!(PositionChoice::new(Fill, Unselected).is_some());
        assert!(PositionChoice::new(Top, Top).is_none());
        assert!(PositionChoice::new(Unselected, Top).is_none());
    }

    #[test]
    fn alcanzan_para_buscar_con_las_dos_o_con_fill() {
        use LobbyPosition::{Fill, Middle, Top, Unselected};
        let pair = |first, second| PositionPair { first, second };

        assert!(pair(Middle, Top).is_complete());
        assert!(pair(Fill, Unselected).is_complete());
        assert!(!pair(Middle, Unselected).is_complete());
        assert!(!pair(Unselected, Unselected).is_complete());
    }

    #[test]
    fn se_escribe_en_mayusculas() {
        let pair = PositionPair {
            first: LobbyPosition::Middle,
            second: LobbyPosition::Unselected,
        };

        assert_eq!(
            serde_json::to_string(&pair).unwrap(),
            r#"{"first":"MIDDLE","second":"UNSELECTED"}"#
        );
    }
}
