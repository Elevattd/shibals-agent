//! Dibuja el ícono de bandeja (un círculo del color del modo) sin archivos de imagen.

use shibals_domain::game_phase::AgentMode;
use tauri::image::Image;

/// Lado del ícono en píxeles (Windows lo escala para la bandeja).
const SIZE: u8 = 32;
/// Centro del círculo.
const CENTER: f32 = 16.0;
/// Radio del círculo, con un píxel de margen.
const RADIUS: f32 = 14.0;

/// Gris: cliente cerrado.
const WAITING_RGB: [u8; 3] = [128, 128, 128];
/// Verde: conectado y atento.
const ATTENTIVE_RGB: [u8; 3] = [46, 204, 113];
/// Verde oscuro: en partida, dormido.
const ASLEEP_RGB: [u8; 3] = [24, 110, 62];

/// El ícono del modo, en RGBA.
pub fn image(mode: AgentMode) -> Image<'static> {
    let [red, green, blue] = color(mode);
    let side = usize::from(SIZE);
    let mut rgba = Vec::with_capacity(side.saturating_mul(side).saturating_mul(4));
    for y in 0..SIZE {
        for x in 0..SIZE {
            rgba.extend_from_slice(&[red, green, blue, coverage(x, y)]);
        }
    }
    Image::new_owned(rgba, u32::from(SIZE), u32::from(SIZE))
}

const fn color(mode: AgentMode) -> [u8; 3] {
    match mode {
        AgentMode::Waiting => WAITING_RGB,
        AgentMode::Attentive => ATTENTIVE_RGB,
        AgentMode::Asleep => ASLEEP_RGB,
    }
}

/// Opacidad del píxel: 255 adentro, 0 afuera y un píxel de borde suavizado.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "el valor está entre 0 y 255 por el clamp"
)]
fn coverage(x: u8, y: u8) -> u8 {
    let dx = f32::from(x) + 0.5 - CENTER;
    let dy = f32::from(y) + 0.5 - CENTER;
    let inside = (RADIUS + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
    (inside * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::{coverage, image};
    use shibals_domain::game_phase::AgentMode;

    #[test]
    fn el_centro_es_opaco_y_las_esquinas_transparentes() {
        assert_eq!(coverage(16, 16), 255);
        assert_eq!(coverage(0, 0), 0);
        assert_eq!(coverage(31, 31), 0);
    }

    #[test]
    fn cada_modo_tiene_su_color() {
        let waiting = image(AgentMode::Waiting);
        let attentive = image(AgentMode::Attentive);

        assert_eq!(waiting.width(), 32);
        assert_ne!(waiting.rgba(), attentive.rgba());
    }
}
