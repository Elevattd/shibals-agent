//! Texto con tope fijo de bytes y sin memoria dinámica: vive en el stack y es `Copy`, como
//! [`crate::bounded_list::BoundedList`], así los nombres del lobby no asignan en cada copia del
//! estado.

use serde::de::Visitor;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Hasta `N` bytes de UTF-8 válido. Lo que no entra se corta en el último carácter entero.
#[derive(Clone, Copy)]
pub struct BoundedText<const N: usize> {
    len: usize,
    bytes: [u8; N],
}

impl<const N: usize> BoundedText<N> {
    /// Texto vacío.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            len: 0,
            bytes: [0; N],
        }
    }

    /// El texto, cortado en el último carácter entero que entra en `N` bytes.
    #[must_use]
    pub fn truncated(text: &str) -> Self {
        let mut end = text.len().min(N);
        while end > 0 && !text.is_char_boundary(end) {
            end = end.saturating_sub(1);
        }
        let mut bounded = Self::new();
        let source = text.as_bytes().get(..end).unwrap_or(&[]);
        if let Some(target) = bounded.bytes.get_mut(..end) {
            target.copy_from_slice(source);
            bounded.len = end;
        }
        bounded
    }

    /// El texto si entra entero en `N` bytes; si no, `None`.
    #[must_use]
    pub fn exact(text: &str) -> Option<Self> {
        (text.len() <= N).then(|| Self::truncated(text))
    }

    /// El texto.
    #[must_use]
    pub fn as_str(&self) -> &str {
        // Siempre es UTF-8 válido: se copió de un `&str` cortado en un borde de carácter.
        self.bytes
            .get(..self.len)
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .unwrap_or("")
    }

    /// Si está vacío.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl<const N: usize> Default for BoundedText<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> PartialEq for BoundedText<N> {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl<const N: usize> Eq for BoundedText<N> {}

impl<const N: usize> std::fmt::Debug for BoundedText<N> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self.as_str(), formatter)
    }
}

impl<const N: usize> Serialize for BoundedText<N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de, const N: usize> Deserialize<'de> for BoundedText<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_str(TextVisitor::<N>)
    }
}

struct TextVisitor<const N: usize>;

impl<const N: usize> Visitor<'_> for TextVisitor<N> {
    type Value = BoundedText<N>;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "un texto de hasta {N} bytes")
    }

    fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<Self::Value, E> {
        BoundedText::exact(text).ok_or_else(|| E::custom("texto demasiado largo"))
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::BoundedText;

    #[test]
    fn guarda_un_texto_que_entra() {
        let text = BoundedText::<16>::truncated("Amigo#LAS");

        assert_eq!(text.as_str(), "Amigo#LAS");
    }

    #[test]
    fn corta_en_el_ultimo_caracter_entero() {
        // "ñ" ocupa dos bytes: con 3 bytes entran "añ" y no la "o".
        let text = BoundedText::<3>::truncated("año");

        assert_eq!(text.as_str(), "añ");
        assert_eq!(BoundedText::<2>::truncated("ñañ").as_str(), "ñ");
    }

    #[test]
    fn exact_rechaza_lo_que_no_entra() {
        assert!(BoundedText::<3>::exact("abcd").is_none());
        assert_eq!(BoundedText::<3>::exact("abc").unwrap().as_str(), "abc");
    }

    #[test]
    fn se_escribe_y_se_lee_como_un_texto_json() {
        let text = BoundedText::<8>::truncated("Bárbaro");

        let json = serde_json::to_string(&text).unwrap();

        assert_eq!(json, "\"Bárbaro\"");
        assert_eq!(serde_json::from_str::<BoundedText<8>>(&json).unwrap(), text);
        assert!(serde_json::from_str::<BoundedText<2>>(&json).is_err());
    }

    proptest! {
        #[test]
        fn cualquier_texto_cortado_es_un_prefijo_valido(text in ".{0,40}") {
            let bounded = BoundedText::<16>::truncated(&text);

            prop_assert!(text.starts_with(bounded.as_str()));
            prop_assert!(bounded.as_str().len() <= 16);
        }
    }
}
