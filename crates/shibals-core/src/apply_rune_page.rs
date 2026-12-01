//! Caso de uso: escribir la página de runas que mandó el celular.
//!
//! El agente escribe siempre en **una sola página propia**, "Shibals": si existe la edita, si no
//! la crea, y si no hay lugar contesta [`ApplyRunePageError::PagesFull`]. **Nunca borra una
//! página del jugador**: el puerto ni siquiera tiene un método para borrar.

use shibals_domain::rune_page::{RunePage, own_page_id};
use thiserror::Error;

use crate::ports::{LcuError, LcuPort};

/// Por qué no se pudo escribir la página.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum ApplyRunePageError {
    /// No existe "Shibals" y el jugador no tiene lugar para otra página.
    #[error("no hay lugar para otra página de runas")]
    PagesFull,
    /// El LCU no hizo lo pedido.
    #[error(transparent)]
    Lcu(#[from] LcuError),
}

/// Edita la página "Shibals" o, si no existe y hay lugar, la crea. En los dos casos queda como
/// la página actual.
///
/// # Errors
///
/// [`ApplyRunePageError::PagesFull`] si hay que crearla y no hay lugar, o
/// [`ApplyRunePageError::Lcu`] si el LCU falló o rechazó la página.
pub async fn apply_rune_page<L: LcuPort>(
    lcu: &mut L,
    page: RunePage,
) -> Result<(), ApplyRunePageError> {
    let pages = lcu.rune_pages().await?;
    if let Some(page_id) = own_page_id(&pages) {
        return Ok(lcu.update_rune_page(page_id, page).await?);
    }
    if !lcu.can_add_rune_page().await? {
        return Err(ApplyRunePageError::PagesFull);
    }
    Ok(lcu.create_rune_page(page).await?)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use shibals_domain::game_phase::GamePhase;
    use shibals_domain::rune_page::{RUNE_PAGE_NAME, RunePage, RunePageSlot};

    use super::{ApplyRunePageError, apply_rune_page};
    use crate::ports::LcuError;
    use crate::test_support::fake_lcu::{FakeLcu, LcuCall};

    fn page() -> RunePage {
        RunePage::parse(&json!({
            "primaryStyleId": 8100,
            "subStyleId": 8300,
            "selectedPerkIds": [9923, 8126, 8137, 8106, 8347, 8321, 5008, 5008, 5001],
        }))
        .unwrap()
    }

    fn slot(id: u64, name: &str) -> RunePageSlot {
        RunePageSlot {
            id,
            name: name.to_owned(),
            is_editable: true,
        }
    }

    fn lcu_with(pages: Vec<RunePageSlot>, can_add_rune_page: bool) -> FakeLcu {
        FakeLcu {
            rune_pages: pages,
            can_add_rune_page,
            ..FakeLcu::in_phase(GamePhase::ChampSelect)
        }
    }

    #[tokio::test]
    async fn edita_la_pagina_shibals_si_existe() {
        let mut lcu = lcu_with(
            vec![slot(1, "Nocturne asesino"), slot(7, RUNE_PAGE_NAME)],
            false,
        );

        let result = apply_rune_page(&mut lcu, page()).await;

        assert_eq!(result, Ok(()));
        assert_eq!(
            lcu.calls,
            vec![LcuCall::RunePages, LcuCall::UpdateRunePage(7, page())]
        );
    }

    #[tokio::test]
    async fn crea_la_pagina_shibals_si_no_existe_y_hay_lugar() {
        let mut lcu = lcu_with(vec![slot(1, "Nocturne asesino")], true);

        let result = apply_rune_page(&mut lcu, page()).await;

        assert_eq!(result, Ok(()));
        assert_eq!(
            lcu.calls,
            vec![
                LcuCall::RunePages,
                LcuCall::CanAddRunePage,
                LcuCall::CreateRunePage(page())
            ]
        );
    }

    #[tokio::test]
    async fn sin_lugar_contesta_paginas_llenas_y_no_toca_ninguna_pagina() {
        let pages = vec![
            slot(1, "iTero"),
            slot(2, "Nocturne asesino"),
            slot(3, "Page 3"),
        ];
        let mut lcu = lcu_with(pages, false);

        let result = apply_rune_page(&mut lcu, page()).await;

        assert_eq!(result, Err(ApplyRunePageError::PagesFull));
        assert_eq!(lcu.calls, vec![LcuCall::RunePages, LcuCall::CanAddRunePage]);
    }

    #[tokio::test]
    async fn si_el_lcu_rechaza_la_pagina_devuelve_el_error() {
        let mut lcu = lcu_with(vec![slot(7, RUNE_PAGE_NAME)], false);
        lcu.command_result = Err(LcuError::UnexpectedResponse);

        let result = apply_rune_page(&mut lcu, page()).await;

        assert_eq!(
            result,
            Err(ApplyRunePageError::Lcu(LcuError::UnexpectedResponse))
        );
    }
}
