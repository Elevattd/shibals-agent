//! Las partidas personalizadas que puede crear el agente: un conjunto **fijo** de plantillas. El
//! celular elige una por su nombre; la configuración que va al LCU sale de acá, nunca de afuera.

use serde::Serialize;

use crate::bounded_text::BoundedText;

/// Prefijo del nombre del lobby personalizado.
const LOBBY_NAME_PREFIX: &str = "Shibals ";

/// Caracteres del sufijo al azar del nombre (base32, sin ambiguos para leer en voz alta).
const SUFFIX_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// Largo del sufijo al azar.
const SUFFIX_LENGTH: usize = 4;

/// Bits que consume cada carácter del sufijo.
const BITS_PER_CHAR: u32 = 5;

/// Jugadores por equipo en las cuatro plantillas.
const TEAM_SIZE: u8 = 5;

/// Grieta del Invocador.
const SUMMONERS_RIFT: u16 = 11;

/// Abismo de los Lamentos (ARAM).
const HOWLING_ABYSS: u16 = 12;

/// Modo de juego de las colas de la Grieta.
const CLASSIC_MODE: &str = "CLASSIC";

/// Modo de juego de ARAM.
const ARAM_MODE: &str = "ARAM";

/// Modo de juego de la herramienta de práctica.
const PRACTICE_TOOL_MODE: &str = "PRACTICETOOL";

/// `gameTypeConfig.id` de "a ciegas": el que usan las personalizadas a ciegas del propio cliente
/// (colas 3100, 3200 y 3140, cliente real del 01/12/2026).
const BLIND_PICK_CONFIG: u16 = 19;

/// `gameTypeConfig.id` de "reclutamiento" (colas 400, 420, 440 y la personalizada 3110).
const DRAFT_PICK_CONFIG: u16 = 18;

/// `gameTypeConfig.id` de "todos al azar" (ARAM 450 y la personalizada 3220).
const ALL_RANDOM_CONFIG: u16 = 21;

/// Una plantilla de partida personalizada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CustomLobbyTemplate {
    /// Grieta 5v5 a ciegas (`custom-rift-blind`).
    RiftBlind,
    /// Grieta 5v5 de reclutamiento (`custom-rift-draft`).
    RiftDraft,
    /// ARAM 5v5 (`custom-aram`).
    Aram,
    /// Herramienta de práctica (`practice-tool`).
    PracticeTool,
}

impl CustomLobbyTemplate {
    /// La plantilla con ese nombre del contrato; otro nombre es `None`.
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "custom-rift-blind" => Some(Self::RiftBlind),
            "custom-rift-draft" => Some(Self::RiftDraft),
            "custom-aram" => Some(Self::Aram),
            "practice-tool" => Some(Self::PracticeTool),
            _ => None,
        }
    }

    /// Modo, mapa y configuración de la plantilla.
    const fn settings(self) -> (&'static str, u16, u16) {
        match self {
            Self::RiftBlind => (CLASSIC_MODE, SUMMONERS_RIFT, BLIND_PICK_CONFIG),
            Self::RiftDraft => (CLASSIC_MODE, SUMMONERS_RIFT, DRAFT_PICK_CONFIG),
            Self::Aram => (ARAM_MODE, HOWLING_ABYSS, ALL_RANDOM_CONFIG),
            Self::PracticeTool => (PRACTICE_TOOL_MODE, SUMMONERS_RIFT, BLIND_PICK_CONFIG),
        }
    }
}

/// Nombre de un lobby personalizado: "Shibals" y cuatro caracteres al azar.
pub type CustomLobbyName = BoundedText<16>;

/// Un pedido de partida personalizada: la plantilla y el nombre del lobby (sin contraseña).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustomLobbyRequest {
    template: CustomLobbyTemplate,
    name: CustomLobbyName,
}

impl CustomLobbyRequest {
    /// El pedido de esa plantilla; `random` arma el sufijo del nombre.
    #[must_use]
    pub fn new(template: CustomLobbyTemplate, random: u64) -> Self {
        let mut name = [0_u8; SUFFIX_LENGTH];
        for (index, slot) in name.iter_mut().enumerate() {
            let shift = u32::try_from(index)
                .unwrap_or(0)
                .saturating_mul(BITS_PER_CHAR);
            let bits = random.checked_shr(shift).unwrap_or(0) & 0x1F;
            *slot = SUFFIX_ALPHABET
                .get(usize::try_from(bits).unwrap_or(0))
                .copied()
                .unwrap_or(b'A');
        }
        let suffix = std::str::from_utf8(&name).unwrap_or("AAAA");
        Self {
            template,
            name: CustomLobbyName::truncated(&format!("{LOBBY_NAME_PREFIX}{suffix}")),
        }
    }

    /// La plantilla.
    #[must_use]
    pub const fn template(&self) -> CustomLobbyTemplate {
        self.template
    }

    /// El nombre del lobby.
    #[must_use]
    pub fn name(&self) -> &str {
        self.name.as_str()
    }

    /// El cuerpo de `POST /lol-lobby/v2/lobby` para esta plantilla.
    #[must_use]
    pub fn body(&self) -> CustomLobbyBody<'_> {
        let (game_mode, map_id, config) = self.template.settings();
        CustomLobbyBody {
            custom_game_lobby: CustomGameLobby {
                configuration: Configuration {
                    game_mode,
                    game_mutator: "",
                    game_server_region: "",
                    map_id,
                    mutators: Mutators { id: config },
                    spectator_policy: "AllAllowed",
                    team_size: TEAM_SIZE,
                },
                lobby_name: self.name(),
                lobby_password: "",
            },
            is_custom: true,
        }
    }
}

/// Cuerpo de `POST /lol-lobby/v2/lobby` para una personalizada.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomLobbyBody<'a> {
    custom_game_lobby: CustomGameLobby<'a>,
    is_custom: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CustomGameLobby<'a> {
    configuration: Configuration,
    lobby_name: &'a str,
    lobby_password: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Configuration {
    game_mode: &'static str,
    game_mutator: &'static str,
    game_server_region: &'static str,
    map_id: u16,
    mutators: Mutators,
    spectator_policy: &'static str,
    team_size: u8,
}

#[derive(Debug, Serialize)]
struct Mutators {
    id: u16,
}

#[cfg(test)]
mod tests {
    use super::{CustomLobbyRequest, CustomLobbyTemplate};

    #[test]
    fn lee_solo_las_cuatro_plantillas() {
        assert_eq!(
            CustomLobbyTemplate::parse("practice-tool"),
            Some(CustomLobbyTemplate::PracticeTool)
        );
        for raw in ["urf", "PRACTICE-TOOL", "custom-rift", ""] {
            assert_eq!(CustomLobbyTemplate::parse(raw), None, "{raw}");
        }
    }

    #[test]
    fn arma_los_cuatro_cuerpos() {
        let cases = [
            (CustomLobbyTemplate::RiftBlind, "CLASSIC", 11, 19),
            (CustomLobbyTemplate::RiftDraft, "CLASSIC", 11, 18),
            (CustomLobbyTemplate::Aram, "ARAM", 12, 21),
            (CustomLobbyTemplate::PracticeTool, "PRACTICETOOL", 11, 19),
        ];
        for (template, mode, map, config) in cases {
            let request = CustomLobbyRequest::new(template, 0);
            let body = serde_json::to_value(request.body()).unwrap();

            assert_eq!(body["isCustom"], true);
            let lobby = &body["customGameLobby"];
            assert_eq!(lobby["lobbyName"], "Shibals AAAA");
            assert_eq!(lobby["lobbyPassword"], "");
            let configuration = &lobby["configuration"];
            assert_eq!(configuration["gameMode"], mode);
            assert_eq!(configuration["mapId"], map);
            assert_eq!(configuration["mutators"]["id"], config);
            assert_eq!(configuration["teamSize"], 5);
        }
    }

    #[test]
    fn el_nombre_lleva_un_sufijo_al_azar() {
        let first = CustomLobbyRequest::new(CustomLobbyTemplate::Aram, 0x1234_5678);
        let second = CustomLobbyRequest::new(CustomLobbyTemplate::Aram, 0x8765_4321);

        assert!(first.name().starts_with("Shibals "));
        assert_eq!(first.name().len(), 12);
        assert_ne!(first.name(), second.name());
    }
}
