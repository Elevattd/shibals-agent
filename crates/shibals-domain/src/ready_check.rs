//! La partida encontrada (ready check): qué respondió el jugador y cuánto le queda.
//!
//! El LCU la manda en `GET /lol-matchmaking/v1/ready-check` y en su evento como
//! `{ state, playerResponse, timer, … }`. El adaptador lee el JSON; acá se
//! interpreta.

use serde::{Deserialize, Serialize};

/// Cuánto dura el ready check en el cliente, en segundos.
pub const READY_CHECK_SECONDS: u8 = 10;

/// Tope de segundos que se aceptan de un tiempo del LCU (un día): lo que pase de ahí se recorta.
const MAX_WHOLE_SECONDS: u32 = 86_400;

/// Qué respondió el jugador, con los nombres del LCU (que son también los del contrato con el
/// server).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlayerResponse {
    /// `None`: todavía no respondió.
    #[serde(rename = "None")]
    Pending,
    /// `Accepted`: aceptó.
    Accepted,
    /// `Declined`: rechazó.
    Declined,
}

impl PlayerResponse {
    /// Interpreta el texto del LCU. Uno desconocido es `None` (no se adivina).
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "None" => Some(Self::Pending),
            "Accepted" => Some(Self::Accepted),
            "Declined" => Some(Self::Declined),
            _ => None,
        }
    }

    /// El nombre del LCU, que es también el del contrato con el server.
    #[must_use]
    pub const fn as_lcu_str(self) -> &'static str {
        match self {
            Self::Pending => "None",
            Self::Accepted => "Accepted",
            Self::Declined => "Declined",
        }
    }
}

/// Un ready check en curso: lo único que sale de la PC (privacidad). Es el
/// `readyCheck` del mensaje `state`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadyCheck {
    /// Qué respondió el jugador.
    pub player_response: PlayerResponse,
    /// Segundos que le quedan (de [`READY_CHECK_SECONDS`] a 0).
    pub seconds_left: u8,
}

impl ReadyCheck {
    /// Interpreta los campos del LCU. Solo hay ready check con `state: "InProgress"`; cualquier
    /// otro estado (`Invalid`, `EveryoneReady`, `StrangerNotReady`…) o una respuesta desconocida
    /// es `None`. `timer` son los segundos que pasaron desde que saltó.
    #[must_use]
    pub fn from_lcu(state: &str, player_response: &str, timer: f64) -> Option<Self> {
        if state != "InProgress" {
            return None;
        }
        let player_response = PlayerResponse::parse(player_response)?;
        let elapsed = u8::try_from(whole_seconds(timer)).unwrap_or(u8::MAX);
        Some(Self {
            player_response,
            seconds_left: READY_CHECK_SECONDS.saturating_sub(elapsed),
        })
    }

    /// Si el jugador todavía no respondió.
    #[must_use]
    pub fn is_pending(self) -> bool {
        self.player_response == PlayerResponse::Pending
    }
}

/// Segundos enteros (para abajo) de un tiempo del LCU, que llega con decimales. Negativo o
/// `NaN` es 0; más de un día, un día.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "el valor ya está recortado a [0, 86400] y sin decimales: entra en un u32"
)]
pub fn whole_seconds(value: f64) -> u32 {
    if value.is_nan() || value <= 0.0 {
        return 0;
    }
    value.min(f64::from(MAX_WHOLE_SECONDS)).floor() as u32
}

#[cfg(test)]
mod tests {
    use super::{PlayerResponse, ReadyCheck, whole_seconds};

    #[test]
    fn lee_un_ready_check_recien_saltado() {
        assert_eq!(
            ReadyCheck::from_lcu("InProgress", "None", 0.0),
            Some(ReadyCheck {
                player_response: PlayerResponse::Pending,
                seconds_left: 10
            })
        );
    }

    #[test]
    fn los_segundos_que_quedan_bajan_con_el_timer_del_lcu() {
        let ready_check = ReadyCheck::from_lcu("InProgress", "Accepted", 3.7);

        assert_eq!(
            ready_check,
            Some(ReadyCheck {
                player_response: PlayerResponse::Accepted,
                seconds_left: 7
            })
        );
    }

    #[test]
    fn nunca_quedan_menos_de_cero_segundos() {
        let ready_check = ReadyCheck::from_lcu("InProgress", "None", 42.0);

        assert_eq!(ready_check.map(|check| check.seconds_left), Some(0));
    }

    #[test]
    fn fuera_de_in_progress_no_hay_ready_check() {
        for state in [
            "Invalid",
            "EveryoneReady",
            "StrangerNotReady",
            "PartyNotReady",
            "Error",
        ] {
            assert_eq!(ReadyCheck::from_lcu(state, "None", 1.0), None, "{state}");
        }
    }

    #[test]
    fn una_respuesta_desconocida_no_se_adivina() {
        assert_eq!(ReadyCheck::from_lcu("InProgress", "Maybe", 1.0), None);
    }

    #[test]
    fn cada_respuesta_vuelve_a_su_nombre_del_lcu() {
        for response in [
            PlayerResponse::Pending,
            PlayerResponse::Accepted,
            PlayerResponse::Declined,
        ] {
            assert_eq!(PlayerResponse::parse(response.as_lcu_str()), Some(response));
        }
    }

    #[test]
    fn solo_esta_pendiente_si_no_respondio() {
        let pending = ReadyCheck {
            player_response: PlayerResponse::Pending,
            seconds_left: 5,
        };
        let declined = ReadyCheck {
            player_response: PlayerResponse::Declined,
            seconds_left: 5,
        };

        assert!(pending.is_pending());
        assert!(!declined.is_pending());
    }

    #[test]
    fn los_segundos_del_lcu_se_redondean_para_abajo_y_se_acotan() {
        assert_eq!(whole_seconds(151.9), 151);
        assert_eq!(whole_seconds(-3.0), 0);
        assert_eq!(whole_seconds(f64::NAN), 0);
        assert_eq!(whole_seconds(f64::INFINITY), 86_400);
    }
}
