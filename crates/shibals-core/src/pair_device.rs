//! Caso de uso: vincular esta PC a una cuenta con un código, como un Smart TV (RFC
//! 8628). Pide un código, lo muestra, abre el navegador y espera a que el dueño lo confirme
//! en la web.

use std::time::Duration;

use shibals_domain::device_token::DeviceToken;
use shibals_domain::pairing::{PairingPoll, PairingTicket};
use thiserror::Error;

use crate::ports::{Clock, Desktop, PairingApi, PairingError};

/// Cuánto vive un código en el server: 10 minutos.
///
/// El agente lleva su propia cuenta en vez de leer `expiresAt`: así no hace falta un parser de
/// fechas, y la consulta que devuelve `404` también corta la espera.
pub const PAIRING_LIFETIME: Duration = Duration::from_mins(10);

/// Cada cuánto se consulta como mínimo (el server dice 3 s; un valor raro no tiene que dejar
/// al agente en un ciclo apretado).
const MIN_POLL_INTERVAL: Duration = Duration::from_secs(1);

/// Cada cuánto se consulta como máximo.
const MAX_POLL_INTERVAL: Duration = Duration::from_secs(30);

/// Por qué no se terminó de vincular con este código.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum PairError {
    /// No se pudo pedir el código (el server no contestó): se reintenta con espera.
    #[error("no se pudo pedir un código: {0}")]
    Start(PairingError),
    /// El código venció sin que nadie lo confirme: se pide otro.
    #[error("el código venció")]
    Expired,
}

/// Vincula la PC.
///
/// `on_code` recibe el código apenas el server lo da (para mostrarlo); `open_browser` abre
/// `verificationUrl` (solo con el primer código de una vinculación: los que siguen a un
/// vencimiento no abren otra pestaña).
///
/// # Errors
///
/// [`PairError::Start`] si no se pudo pedir el código, o [`PairError::Expired`] si pasaron los
/// 10 minutos (o el server ya no conoce la vinculación) sin que se confirme.
pub async fn pair_device<A: PairingApi, D: Desktop, C: Clock>(
    api: &mut A,
    desktop: &D,
    clock: &C,
    device_name: &str,
    open_browser: bool,
    mut on_code: impl FnMut(&PairingTicket),
) -> Result<DeviceToken, PairError> {
    let ticket = api.start(device_name).await.map_err(PairError::Start)?;
    on_code(&ticket);
    if open_browser && desktop.open_url(&ticket.verification_url).is_err() {
        tracing::warn!("no se pudo abrir el navegador: el código queda en la ventana");
    }
    let deadline = clock.now().checked_add(PAIRING_LIFETIME);
    let interval = ticket.interval.clamp(MIN_POLL_INTERVAL, MAX_POLL_INTERVAL);
    loop {
        clock.sleep(interval).await;
        if deadline.is_none_or(|deadline| clock.now() >= deadline) {
            return Err(PairError::Expired);
        }
        match api.poll(&ticket).await {
            Ok(PairingPoll::Confirmed(token)) => return Ok(token),
            Ok(PairingPoll::Pending) => {}
            Ok(PairingPoll::Gone) => return Err(PairError::Expired),
            // Un corte de red no tira la vinculación: se vuelve a consultar hasta el vencimiento.
            Err(error) => tracing::warn!(%error, "no se pudo consultar la vinculación"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use shibals_domain::device_token::DeviceToken;
    use shibals_domain::pairing::PairingPoll;

    use super::{PAIRING_LIFETIME, PairError, pair_device};
    use crate::ports::PairingError;
    use crate::test_support::fake_desktop::FakeDesktop;
    use crate::test_support::fake_pairing_api::{FakePairingApi, ticket};
    use crate::test_support::manual_clock::ManualClock;

    fn token(raw: &str) -> DeviceToken {
        DeviceToken::new(raw.to_owned()).unwrap()
    }

    #[tokio::test]
    async fn muestra_el_codigo_abre_el_navegador_y_devuelve_el_token_al_confirmar() {
        let mut api = FakePairingApi::default();
        api.tickets.push_back(Ok(ticket("K7Q-4MZ")));
        api.polls.push_back(Ok(PairingPoll::Pending));
        api.polls
            .push_back(Ok(PairingPoll::Confirmed(token("tok-1"))));
        let desktop = FakeDesktop::default();
        let clock = ManualClock::default();
        let mut codes = Vec::new();

        let result = pair_device(&mut api, &desktop, &clock, "PC-DE-JUAN", true, |ticket| {
            codes.push(ticket.user_code.clone());
        })
        .await;

        assert_eq!(result.unwrap().expose(), "tok-1");
        assert_eq!(codes, vec!["K7Q-4MZ".to_owned()]);
        assert_eq!(
            *desktop.opened.borrow(),
            vec!["http://web.test/vincular?code=K7Q-4MZ".to_owned()]
        );
        assert_eq!(api.started_with, vec!["PC-DE-JUAN".to_owned()]);
    }

    #[tokio::test]
    async fn consulta_cada_el_intervalo_que_dijo_el_server() {
        let mut api = FakePairingApi::default();
        api.tickets.push_back(Ok(ticket("K7Q-4MZ")));
        api.polls.push_back(Ok(PairingPoll::Pending));
        api.polls
            .push_back(Ok(PairingPoll::Confirmed(token("tok"))));
        let clock = ManualClock::default();

        pair_device(
            &mut api,
            &FakeDesktop::default(),
            &clock,
            "PC",
            false,
            |_| {},
        )
        .await
        .unwrap();

        assert_eq!(*clock.sleeps.borrow(), vec![Duration::from_secs(3); 2]);
    }

    #[tokio::test]
    async fn sin_abrir_el_navegador_si_no_se_pide() {
        let mut api = FakePairingApi::default();
        api.tickets.push_back(Ok(ticket("K7Q-4MZ")));
        api.polls
            .push_back(Ok(PairingPoll::Confirmed(token("tok"))));
        let desktop = FakeDesktop::default();

        pair_device(
            &mut api,
            &desktop,
            &ManualClock::default(),
            "PC",
            false,
            |_| {},
        )
        .await
        .unwrap();

        assert!(desktop.opened.borrow().is_empty());
    }

    #[tokio::test]
    async fn si_no_se_puede_abrir_el_navegador_sigue_esperando() {
        let mut api = FakePairingApi::default();
        api.tickets.push_back(Ok(ticket("K7Q-4MZ")));
        api.polls
            .push_back(Ok(PairingPoll::Confirmed(token("tok"))));
        let desktop = FakeDesktop::default();
        desktop.open_fails.set(true);

        let result = pair_device(
            &mut api,
            &desktop,
            &ManualClock::default(),
            "PC",
            true,
            |_| {},
        )
        .await;

        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn un_corte_de_red_al_consultar_no_tira_la_vinculacion() {
        let mut api = FakePairingApi::default();
        api.tickets.push_back(Ok(ticket("K7Q-4MZ")));
        api.polls.push_back(Err(PairingError::Unreachable));
        api.polls
            .push_back(Ok(PairingPoll::Confirmed(token("tok"))));

        let result = pair_device(
            &mut api,
            &FakeDesktop::default(),
            &ManualClock::default(),
            "PC",
            false,
            |_| {},
        )
        .await;

        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn si_el_server_ya_no_conoce_la_vinculacion_el_codigo_vencio() {
        let mut api = FakePairingApi::default();
        api.tickets.push_back(Ok(ticket("K7Q-4MZ")));
        api.polls.push_back(Ok(PairingPoll::Gone));

        let result = pair_device(
            &mut api,
            &FakeDesktop::default(),
            &ManualClock::default(),
            "PC",
            false,
            |_| {},
        )
        .await;

        assert_eq!(result.unwrap_err(), PairError::Expired);
    }

    #[tokio::test]
    async fn a_los_diez_minutos_sin_confirmar_el_codigo_vence() {
        let mut api = FakePairingApi::default();
        api.tickets.push_back(Ok(ticket("K7Q-4MZ")));
        let clock = ManualClock::default();

        let result = pair_device(
            &mut api,
            &FakeDesktop::default(),
            &clock,
            "PC",
            false,
            |_| {},
        )
        .await;

        assert_eq!(result.unwrap_err(), PairError::Expired);
        let waited: Duration = clock.sleeps.borrow().iter().sum();
        assert!(waited >= PAIRING_LIFETIME);
    }

    #[tokio::test]
    async fn si_no_se_puede_pedir_el_codigo_devuelve_el_error() {
        let mut api = FakePairingApi::default();
        api.tickets.push_back(Err(PairingError::Unreachable));

        let result = pair_device(
            &mut api,
            &FakeDesktop::default(),
            &ManualClock::default(),
            "PC",
            true,
            |_| {},
        )
        .await;

        assert_eq!(
            result.unwrap_err(),
            PairError::Start(PairingError::Unreachable)
        );
    }
}
