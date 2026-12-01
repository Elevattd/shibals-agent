//! La espera entre reintentos de conexión con el server: creciente y con un poco de azar.

use std::time::Duration;

/// Primera espera.
const FIRST_DELAY_MS: u64 = 1_000;

/// Tope de la espera (toda espera tiene tope).
const MAX_DELAY_MS: u64 = 60_000;

/// Cuánto del tiempo se puede restar por azar: hasta un cuarto (así nunca pasa del tope y varios
/// agentes no reintentan todos a la vez después de una caída del server).
const JITTER_FRACTION: u64 = 4;

/// Semilla de reemplazo para el 0 (xorshift se queda clavado en 0).
const FALLBACK_SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// Espera de reconexión: 1 s, 2 s, 4 s… con tope de 60 s y azar. Es determinista dado el
/// `seed`: los tests fijan la semilla.
#[derive(Debug, Clone)]
pub struct ReconnectPolicy {
    attempt: u32,
    random: u64,
}

impl ReconnectPolicy {
    /// Arranca desde la primera espera. `seed` alimenta el azar (cualquier valor sirve).
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self {
            attempt: 0,
            random: if seed == 0 { FALLBACK_SEED } else { seed },
        }
    }

    /// Vuelve a la primera espera (la conexión anduvo bien un rato).
    pub const fn reset(&mut self) {
        self.attempt = 0;
    }

    /// La próxima espera. Con `relaxed` (cliente de LoL cerrado y sin ventana abierta: nadie
    /// está esperando) siempre es la del tope: no hay apuro.
    pub fn next_delay(&mut self, relaxed: bool) -> Duration {
        let base = if relaxed {
            MAX_DELAY_MS
        } else {
            FIRST_DELAY_MS
                .checked_shl(self.attempt)
                .map_or(MAX_DELAY_MS, |delay| delay.min(MAX_DELAY_MS))
        };
        self.attempt = self.attempt.saturating_add(1).min(32);
        let spread = base.checked_div(JITTER_FRACTION).unwrap_or(0);
        let jitter = self
            .next_random()
            .checked_rem(spread.saturating_add(1))
            .unwrap_or(0);
        Duration::from_millis(base.saturating_sub(jitter))
    }

    /// xorshift64: sin dependencias, alcanza para repartir reintentos.
    const fn next_random(&mut self) -> u64 {
        let mut value = self.random;
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
        self.random = value;
        value
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{MAX_DELAY_MS, ReconnectPolicy};

    #[test]
    fn las_esperas_crecen_al_doble_con_hasta_un_cuarto_menos_por_azar() {
        let mut policy = ReconnectPolicy::new(7);

        for base_ms in [1_000_u64, 2_000, 4_000, 8_000, 16_000, 32_000] {
            let delay = policy.next_delay(false);
            assert!(
                delay <= Duration::from_millis(base_ms)
                    && delay >= Duration::from_millis(base_ms * 3 / 4),
                "{delay:?} vs {base_ms} ms"
            );
        }
    }

    #[test]
    fn nunca_pasa_del_tope_de_60_segundos() {
        let mut policy = ReconnectPolicy::new(7);

        for _ in 0..100 {
            assert!(policy.next_delay(false) <= Duration::from_millis(MAX_DELAY_MS));
        }
    }

    #[test]
    fn despues_de_un_reset_vuelve_a_la_primera_espera() {
        let mut policy = ReconnectPolicy::new(7);
        for _ in 0..5 {
            policy.next_delay(false);
        }

        policy.reset();

        assert!(policy.next_delay(false) <= Duration::from_secs(1));
    }

    #[test]
    fn sin_apuro_siempre_espera_cerca_del_tope() {
        let mut policy = ReconnectPolicy::new(7);

        for _ in 0..5 {
            let delay = policy.next_delay(true);
            assert!(
                delay >= Duration::from_secs(45) && delay <= Duration::from_secs(60),
                "{delay:?}"
            );
        }
    }

    #[test]
    fn el_azar_cambia_la_espera_entre_semillas() {
        let first = ReconnectPolicy::new(1).next_delay(true);
        let second = ReconnectPolicy::new(2).next_delay(true);

        assert_ne!(first, second);
    }

    #[test]
    fn la_semilla_cero_no_deja_el_azar_clavado() {
        let mut policy = ReconnectPolicy::new(0);

        assert_ne!(policy.next_delay(true), policy.next_delay(true));
    }
}
