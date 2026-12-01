//! Caso de uso: aceptar solo la partida encontrada si la cuenta lo pidió.
//!
//! Se decide en la PC, no en el server: el celular puede estar apagado o sin señal. La espera la
//! hace la máquina de estados del agente ([`crate::watch_client`]) con el [`crate::ports::Clock`];
//! acá solo se lleva la cuenta de cuándo toca.

use std::time::{Duration, Instant};

use shibals_domain::agent_settings::AutoAcceptSetting;
use shibals_domain::ready_check::ReadyCheck;

/// Lo que espera el agente antes de aceptar solo: deja un momento para que el jugador, si está
/// en la PC, acepte o rechace él.
pub const AUTO_ACCEPT_DELAY: Duration = Duration::from_secs(2);

/// Auto-aceptar: la configuración de la cuenta y, si hay un ready check sin responder, cuándo se
/// acepta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AutoAccept {
    setting: AutoAcceptSetting,
    due_at: Option<Instant>,
}

impl AutoAccept {
    /// Apagado y sin nada programado (lo de fábrica, hasta que el server mande `settings`).
    pub const OFF: Self = Self {
        setting: AutoAcceptSetting::Off,
        due_at: None,
    };

    /// La configuración actual.
    #[must_use]
    pub const fn setting(&self) -> AutoAcceptSetting {
        self.setting
    }

    /// Cuándo toca aceptar, si hay un ready check esperando.
    #[must_use]
    pub const fn due_at(&self) -> Option<Instant> {
        self.due_at
    }

    /// Aplica la configuración nueva que mandó el server y vuelve a mirar el ready check actual
    /// (activarlo con el ready check en curso acepta a los 2 s).
    pub fn configure(
        &mut self,
        setting: AutoAcceptSetting,
        ready_check: Option<ReadyCheck>,
        now: Instant,
    ) {
        self.setting = setting;
        self.observe(ready_check, now);
    }

    /// Mira el ready check: si está activo y el jugador no respondió, programa aceptar a los
    /// [`AUTO_ACCEPT_DELAY`] (una sola vez por ready check); si no, cancela lo programado.
    pub fn observe(&mut self, ready_check: Option<ReadyCheck>, now: Instant) {
        let waiting = self.setting == AutoAcceptSetting::On
            && ready_check.is_some_and(ReadyCheck::is_pending);
        if !waiting {
            self.due_at = None;
            return;
        }
        if self.due_at.is_none() {
            self.due_at = now.checked_add(AUTO_ACCEPT_DELAY);
        }
    }

    /// Venció la espera: deja de esperar y dice si había algo programado (si se canceló en el
    /// medio, no hay que aceptar).
    pub const fn fire(&mut self) -> bool {
        self.due_at.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use shibals_domain::agent_settings::AutoAcceptSetting;
    use shibals_domain::ready_check::{PlayerResponse, ReadyCheck};

    use super::{AUTO_ACCEPT_DELAY, AutoAccept};

    const fn ready_check(player_response: PlayerResponse) -> ReadyCheck {
        ReadyCheck {
            player_response,
            seconds_left: 10,
        }
    }

    fn turned_on(now: Instant) -> AutoAccept {
        let mut auto_accept = AutoAccept::default();
        auto_accept.configure(AutoAcceptSetting::On, None, now);
        auto_accept
    }

    #[test]
    fn activo_programa_aceptar_a_los_2_s_de_saltar_el_ready_check() {
        let now = Instant::now();
        let mut auto_accept = turned_on(now);

        auto_accept.observe(Some(ready_check(PlayerResponse::Pending)), now);

        assert_eq!(auto_accept.due_at(), now.checked_add(AUTO_ACCEPT_DELAY));
    }

    #[test]
    fn apagado_no_programa_nada() {
        let now = Instant::now();
        let mut auto_accept = AutoAccept::default();

        auto_accept.observe(Some(ready_check(PlayerResponse::Pending)), now);

        assert_eq!(auto_accept.due_at(), None);
        assert!(!auto_accept.fire());
    }

    #[test]
    fn si_el_jugador_ya_respondio_no_programa_nada() {
        let now = Instant::now();
        let mut auto_accept = turned_on(now);

        auto_accept.observe(Some(ready_check(PlayerResponse::Declined)), now);

        assert_eq!(auto_accept.due_at(), None);
    }

    #[test]
    fn los_eventos_siguientes_del_mismo_ready_check_no_corren_la_espera() {
        let now = Instant::now();
        let later = now.checked_add(Duration::from_secs(1)).unwrap();
        let mut auto_accept = turned_on(now);

        auto_accept.observe(Some(ready_check(PlayerResponse::Pending)), now);
        auto_accept.observe(Some(ready_check(PlayerResponse::Pending)), later);

        assert_eq!(auto_accept.due_at(), now.checked_add(AUTO_ACCEPT_DELAY));
    }

    #[test]
    fn si_el_jugador_responde_antes_se_cancela() {
        let now = Instant::now();
        let mut auto_accept = turned_on(now);
        auto_accept.observe(Some(ready_check(PlayerResponse::Pending)), now);

        auto_accept.observe(Some(ready_check(PlayerResponse::Accepted)), now);

        assert!(!auto_accept.fire());
    }

    #[test]
    fn activarlo_con_el_ready_check_en_curso_lo_programa() {
        let now = Instant::now();
        let mut auto_accept = AutoAccept::default();

        auto_accept.configure(
            AutoAcceptSetting::On,
            Some(ready_check(PlayerResponse::Pending)),
            now,
        );

        assert!(auto_accept.fire());
        assert!(!auto_accept.fire());
    }
}
