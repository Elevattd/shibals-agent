//! Caso de uso: elegir la skin o el chroma que mandó el celular.
//!
//! El id se valida contra las skins y chromas **desbloqueados** del campeón confirmado, que el
//! agente leyó del carrusel del LCU: un id que no está ahí nunca llega al cliente.

use shibals_domain::skins::{MySkins, SkinId};
use thiserror::Error;

use crate::ports::{LcuError, LcuPort};

/// Por qué no se eligió la skin.
#[derive(Debug, Error, Clone, Copy, PartialEq, Eq)]
pub enum SelectSkinError {
    /// No está entre las desbloqueadas (o todavía no hay campeón confirmado).
    #[error("la skin no está desbloqueada")]
    NotOwned,
    /// El LCU no hizo lo pedido.
    #[error(transparent)]
    Lcu(#[from] LcuError),
}

/// Elige la skin si está desbloqueada para el campeón confirmado del jugador.
///
/// # Errors
///
/// [`SelectSkinError::NotOwned`] sin skins (sin campeón confirmado) o con un id que no está
/// entre los desbloqueados (sin tocar el LCU), o [`SelectSkinError::Lcu`] si el LCU falló.
pub async fn select_skin<L: LcuPort>(
    lcu: &mut L,
    my_skins: Option<&MySkins>,
    skin: SkinId,
) -> Result<(), SelectSkinError> {
    let owned = my_skins.is_some_and(|skins| skins.contains(skin));
    if !owned {
        return Err(SelectSkinError::NotOwned);
    }
    Ok(lcu.select_skin(skin).await?)
}

#[cfg(test)]
mod tests {
    use shibals_domain::game_phase::GamePhase;
    use shibals_domain::skins::{MySkins, SkinId};

    use super::{SelectSkinError, select_skin};
    use crate::ports::LcuError;
    use crate::test_support::fake_lcu::{FakeLcu, LcuCall};

    fn skin(id: i64) -> SkinId {
        SkinId::from_lcu(id).unwrap()
    }

    /// Jhin confirmado: la base, una skin y uno de sus chromas desbloqueados.
    fn with_jhin_skins() -> MySkins {
        MySkins::from_carousel(
            br##"[{"id": 202000, "unlocked": true},
                 {"id": 202001, "unlocked": true, "childSkins": [
                    {"id": 202010, "unlocked": true, "colors": ["#2E38C4"]},
                    {"id": 202011, "unlocked": false}]},
                 {"id": 202005, "unlocked": false}]"##,
        )
        .unwrap()
    }

    #[tokio::test]
    async fn elige_una_skin_o_un_chroma_desbloqueado() {
        let mut lcu = FakeLcu::in_phase(GamePhase::ChampSelect);
        let skins = with_jhin_skins();

        let chosen_skin = select_skin(&mut lcu, Some(&skins), skin(202_001)).await;
        let chosen_chroma = select_skin(&mut lcu, Some(&skins), skin(202_010)).await;

        assert_eq!((chosen_skin, chosen_chroma), (Ok(()), Ok(())));
        assert_eq!(
            lcu.calls,
            vec![
                LcuCall::SelectSkin(skin(202_001)),
                LcuCall::SelectSkin(skin(202_010))
            ]
        );
    }

    #[tokio::test]
    async fn una_skin_o_un_chroma_bloqueado_da_skin_not_owned_sin_llamar_al_lcu() {
        let mut lcu = FakeLcu::in_phase(GamePhase::ChampSelect);
        let skins = with_jhin_skins();

        for locked in [202_005, 202_011, 103_001] {
            let result = select_skin(&mut lcu, Some(&skins), skin(locked)).await;

            assert_eq!(result, Err(SelectSkinError::NotOwned), "{locked}");
        }
        assert_eq!(lcu.calls, Vec::new());
    }

    #[tokio::test]
    async fn sin_campeon_confirmado_no_hay_skins() {
        let mut lcu = FakeLcu::in_phase(GamePhase::ChampSelect);

        let result = select_skin(&mut lcu, None, skin(202_001)).await;

        assert_eq!(result, Err(SelectSkinError::NotOwned));
        assert_eq!(lcu.calls, Vec::new());
    }

    #[tokio::test]
    async fn si_el_lcu_falla_devuelve_el_error() {
        let mut lcu = FakeLcu::in_phase(GamePhase::ChampSelect);
        lcu.command_result = Err(LcuError::UnexpectedResponse);

        let result = select_skin(&mut lcu, Some(&with_jhin_skins()), skin(202_001)).await;

        assert_eq!(
            result,
            Err(SelectSkinError::Lcu(LcuError::UnexpectedResponse))
        );
    }
}
