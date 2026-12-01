//! Lista con tope fijo y sin memoria dinámica: vive en el stack y es `Copy`, así el estado del
//! agente (que se compara y se copia en cada evento) no asigna.

use serde::de::{SeqAccess, Visitor};
use serde::ser::SerializeSeq;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Hasta `N` elementos `T`, en orden. Lo que no entra se rechaza, no se pierde en silencio.
#[derive(Clone, Copy)]
pub struct BoundedList<T: Copy + Default, const N: usize> {
    len: usize,
    items: [T; N],
}

impl<T: Copy + Default, const N: usize> BoundedList<T, N> {
    /// Lista vacía.
    #[must_use]
    pub fn new() -> Self {
        Self {
            len: 0,
            items: [T::default(); N],
        }
    }

    /// Agrega un elemento al final.
    ///
    /// # Errors
    ///
    /// [`Full`] si ya tiene `N` elementos (la lista queda igual).
    pub fn push(&mut self, item: T) -> Result<(), Full> {
        let slot = self.items.get_mut(self.len).ok_or(Full)?;
        *slot = item;
        self.len = self.len.saturating_add(1);
        Ok(())
    }

    /// Los elementos, en orden.
    #[must_use]
    pub fn as_slice(&self) -> &[T] {
        self.items.get(..self.len).unwrap_or(&[])
    }

    /// Cuántos elementos tiene.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Si está vacía.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Arma la lista con los primeros `N` elementos de un iterador; el resto se descarta.
    #[must_use]
    pub fn truncated_from(items: impl IntoIterator<Item = T>) -> Self {
        let mut list = Self::new();
        for item in items.into_iter().take(N) {
            // No falla: se tomaron como mucho `N`.
            let _ = list.push(item);
        }
        list
    }
}

impl<T: Copy + Default + PartialEq, const N: usize> BoundedList<T, N> {
    /// Si tiene el elemento.
    #[must_use]
    pub fn contains(&self, item: &T) -> bool {
        self.as_slice().contains(item)
    }
}

impl<T: Copy + Default, const N: usize> Default for BoundedList<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy + Default + PartialEq, const N: usize> PartialEq for BoundedList<T, N> {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

impl<T: Copy + Default + Eq, const N: usize> Eq for BoundedList<T, N> {}

impl<T: Copy + Default + std::fmt::Debug, const N: usize> std::fmt::Debug for BoundedList<T, N> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_list().entries(self.as_slice()).finish()
    }
}

/// La lista ya tenía todos los elementos que admite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("la lista está llena")]
pub struct Full;

impl<T: Copy + Default + Serialize, const N: usize> Serialize for BoundedList<T, N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(self.len))?;
        for item in self.as_slice() {
            seq.serialize_element(item)?;
        }
        seq.end()
    }
}

impl<'de, T: Copy + Default + Deserialize<'de>, const N: usize> Deserialize<'de>
    for BoundedList<T, N>
{
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_seq(BoundedVisitor(std::marker::PhantomData))
    }
}

struct BoundedVisitor<T, const N: usize>(std::marker::PhantomData<T>);

impl<'de, T: Copy + Default + Deserialize<'de>, const N: usize> Visitor<'de>
    for BoundedVisitor<T, N>
{
    type Value = BoundedList<T, N>;

    fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "una lista de hasta {N} elementos")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let mut list = BoundedList::new();
        while let Some(item) = seq.next_element()? {
            list.push(item)
                .map_err(|_| serde::de::Error::custom("demasiados elementos"))?;
        }
        Ok(list)
    }
}

#[cfg(test)]
mod tests {
    use super::{BoundedList, Full};

    #[test]
    fn guarda_hasta_el_tope_y_rechaza_el_siguiente() {
        let mut list = BoundedList::<u16, 2>::new();

        assert_eq!(list.push(1), Ok(()));
        assert_eq!(list.push(2), Ok(()));
        assert_eq!(list.push(3), Err(Full));
        assert_eq!(list.as_slice(), &[1, 2]);
    }

    #[test]
    fn se_escribe_y_se_lee_como_una_lista_json() {
        let list = BoundedList::<u16, 4>::truncated_from([7, 8]);

        let json = serde_json::to_string(&list).unwrap();
        let back: BoundedList<u16, 4> = serde_json::from_str(&json).unwrap();

        assert_eq!(json, "[7,8]");
        assert_eq!(back, list);
    }

    #[test]
    fn leer_mas_de_lo_que_entra_es_un_error() {
        assert!(serde_json::from_str::<BoundedList<u16, 2>>("[1,2,3]").is_err());
    }

    #[test]
    fn dos_listas_son_iguales_si_tienen_lo_mismo() {
        let mut first = BoundedList::<u16, 3>::truncated_from([1, 2, 3]);
        first = BoundedList::truncated_from(first.as_slice().iter().copied().take(2));

        assert_eq!(first, BoundedList::truncated_from([1, 2]));
    }
}
