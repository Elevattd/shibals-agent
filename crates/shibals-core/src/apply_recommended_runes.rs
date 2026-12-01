//! Caso de uso: escribir en la página "Shibals" una de las runas recomendadas por el cliente de
//! LoL.
//!
//! De afuera llega **solo el índice**: las runas salen del estado del propio agente (las que leyó
//! del LCU para el campeón del jugador). Se escriben como la página del celular (editar o crear
//! "Shibals", nunca borrar una página del jugador). Los hechizos sugeridos no se tocan: si el
//! jugador los quiere, la web manda `set-summoner-spells`.

use shibals_domain::recommended_runes::{RecommendationIndex, RecommendedRunes};
use thiserror::Error;

use crate::apply_rune_page::{ApplyRunePageError, apply_rune_page};
use crate::ports::LcuPort;

/// Por qué no se aplicó la recomendación.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum ApplyRecommendedRunesError {
    /// No hay recomendación en ese índice (o todavía no hay campeón, o no llegaron).
    #[error("no hay esa recomendación de runas")]
    NotFound,
    /// No se pudo escribir la página.
    #[error(transparent)]
    RunePage(#[from] ApplyRunePageError),
}

/// Aplica la recomendación `index` de las que tiene el agente.
///
/// # Errors
///
/// [`ApplyRecommendedRunesError::NotFound`] sin esa recomendación (sin tocar el LCU), o
/// [`ApplyRecommendedRunesError::RunePage`] si no hay lugar para "Shibals" o el LCU falló.
pub async fn apply_recommended_runes<L: LcuPort>(
    lcu: &mut L,
    recommended: Option<&RecommendedRunes>,
    index: RecommendationIndex,
) -> Result<(), ApplyRecommendedRunesError> {
    let page = recommended
        .and_then(|runes| runes.get(index))
        .ok_or(ApplyRecommendedRunesError::NotFound)?;
    Ok(apply_rune_page(lcu, page.runes()).await?)
}

#[cfg(test)]
mod tests {
    use shibals_domain::game_phase::GamePhase;
    use shibals_domain::recommended_runes::{RecommendationIndex, RecommendedRunes};
    use shibals_domain::rune_page::{RUNE_PAGE_NAME, RunePageSlot};

    use super::{ApplyRecommendedRunesError, apply_recommended_runes};
    use crate::apply_rune_page::ApplyRunePageError;
    use crate::test_support::fake_lcu::{FakeLcu, LcuCall};

    /// Dos recomendaciones de Pantheon top, como las del cliente real.
    fn pantheon() -> RecommendedRunes {
        RecommendedRunes::from_lcu(
            br#"[{"primaryPerkStyleId": 8000, "secondaryPerkStyleId": 8200, "summonerSpellIds": [4, 14],
                  "perks": [{"id": 8005}, {"id": 8009}, {"id": 9105}, {"id": 8299},
                            {"id": 8237}, {"id": 8210}, {"id": 5008}, {"id": 5008}, {"id": 5001}]},
                 {"primaryPerkStyleId": 8000, "secondaryPerkStyleId": 8400,
                  "perks": [{"id": 8010}, {"id": 8009}, {"id": 9105}, {"id": 8299},
                            {"id": 8429}, {"id": 8451}, {"id": 5005}, {"id": 5008}, {"id": 5001}]}]"#,
        )
        .unwrap()
    }

    fn index(raw: i64) -> RecommendationIndex {
        RecommendationIndex::from_command(raw).unwrap()
    }

    fn with_shibals_page() -> FakeLcu {
        FakeLcu {
            rune_pages: vec![RunePageSlot {
                id: 7,
                name: RUNE_PAGE_NAME.to_owned(),
                is_editable: true,
            }],
            ..FakeLcu::in_phase(GamePhase::ChampSelect)
        }
    }

    #[tokio::test]
    async fn escribe_la_recomendacion_pedida_en_shibals_sin_tocar_los_hechizos() {
        let mut lcu = with_shibals_page();
        let runes = pantheon();

        let result = apply_recommended_runes(&mut lcu, Some(&runes), index(1)).await;

        assert_eq!(result, Ok(()));
        let second = runes.get(index(1)).unwrap().runes();
        assert_eq!(
            lcu.calls,
            vec![LcuCall::RunePages, LcuCall::UpdateRunePage(7, second)]
        );
    }

    #[tokio::test]
    async fn un_indice_sin_recomendacion_da_error_sin_llamar_al_lcu() {
        let mut lcu = with_shibals_page();
        let runes = pantheon();

        let out_of_range = apply_recommended_runes(&mut lcu, Some(&runes), index(2)).await;
        let without_any = apply_recommended_runes(&mut lcu, None, index(0)).await;

        assert_eq!(out_of_range, Err(ApplyRecommendedRunesError::NotFound));
        assert_eq!(without_any, Err(ApplyRecommendedRunesError::NotFound));
        assert_eq!(lcu.calls, Vec::new());
    }

    #[tokio::test]
    async fn sin_lugar_para_shibals_contesta_paginas_llenas() {
        let mut lcu = FakeLcu {
            can_add_rune_page: false,
            ..FakeLcu::in_phase(GamePhase::ChampSelect)
        };

        let result = apply_recommended_runes(&mut lcu, Some(&pantheon()), index(0)).await;

        assert_eq!(
            result,
            Err(ApplyRecommendedRunesError::RunePage(
                ApplyRunePageError::PagesFull
            ))
        );
        assert_eq!(lcu.calls, vec![LcuCall::RunePages, LcuCall::CanAddRunePage]);
    }
}
