//! Caché de las runas recomendadas: las últimas combinaciones de campeón, posición y
//! mapa que se pidieron en esta selección, para no volver a pedirlas al ir y volver entre
//! campeones.
//!
//! Acotada y sin asignaciones: un arreglo fijo que, lleno, pisa la más
//! vieja. Se vacía al salir de la selección.

use shibals_domain::recommended_runes::{RecommendationKey, RecommendedRunes};

/// Combinaciones que se guardan como máximo.
pub const MAX_CACHED_RECOMMENDATIONS: usize = 8;

/// Una combinación y sus recomendaciones.
type Entry = (RecommendationKey, RecommendedRunes);

/// Las últimas [`MAX_CACHED_RECOMMENDATIONS`] combinaciones pedidas.
#[derive(Debug, Default)]
pub struct RecommendationsCache {
    entries: [Option<Entry>; MAX_CACHED_RECOMMENDATIONS],
    /// Dónde va la próxima combinación nueva (la más vieja, si está lleno).
    next: usize,
}

impl RecommendationsCache {
    /// Vacía.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: [None; MAX_CACHED_RECOMMENDATIONS],
            next: 0,
        }
    }

    /// Las recomendaciones de esa combinación, si ya se pidieron.
    #[must_use]
    pub fn get(&self, key: RecommendationKey) -> Option<RecommendedRunes> {
        self.entries
            .iter()
            .flatten()
            .find(|(cached, _)| *cached == key)
            .map(|(_, runes)| *runes)
    }

    /// Guarda las recomendaciones de una combinación. Si ya estaba, las reemplaza; si está lleno,
    /// pisa la más vieja.
    pub fn insert(&mut self, key: RecommendationKey, runes: RecommendedRunes) {
        let existing = self
            .entries
            .iter_mut()
            .flatten()
            .find(|(cached, _)| *cached == key);
        if let Some(entry) = existing {
            entry.1 = runes;
            return;
        }
        if let Some(slot) = self.entries.get_mut(self.next) {
            *slot = Some((key, runes));
        }
        self.next = self
            .next
            .saturating_add(1)
            .checked_rem(MAX_CACHED_RECOMMENDATIONS)
            .unwrap_or(0);
    }

    /// Cuántas combinaciones hay.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.iter().flatten().count()
    }

    /// Si no hay ninguna.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Olvida todo (al salir de la selección).
    pub const fn clear(&mut self) {
        *self = Self::new();
    }
}

#[cfg(test)]
mod tests {
    use shibals_domain::champ_select::Position;
    use shibals_domain::champion_id::ChampionId;
    use shibals_domain::recommended_runes::{MapId, RecommendationKey, RecommendedRunes};

    use super::{MAX_CACHED_RECOMMENDATIONS, RecommendationsCache};

    fn key(champion: i64) -> RecommendationKey {
        RecommendationKey {
            champion: ChampionId::from_lcu(champion).unwrap(),
            position: Some(Position::Top),
            map: MapId::SUMMONERS_RIFT,
        }
    }

    /// Una recomendación válida, para distinguir de una lista vacía.
    fn one_page() -> RecommendedRunes {
        RecommendedRunes::from_lcu(
            br#"[{"primaryPerkStyleId": 8000, "secondaryPerkStyleId": 8200,
                  "perks": [{"id": 8005}, {"id": 8009}, {"id": 9105}, {"id": 8299},
                            {"id": 8237}, {"id": 8210}, {"id": 5008}, {"id": 5008},
                            {"id": 5001}]}]"#,
        )
        .unwrap()
    }

    #[test]
    fn devuelve_lo_guardado_para_la_misma_combinacion() {
        let mut cache = RecommendationsCache::new();

        cache.insert(key(80), one_page());

        assert_eq!(cache.get(key(80)), Some(one_page()));
        assert_eq!(cache.get(key(81)), None);
        let other_position = RecommendationKey {
            position: None,
            ..key(80)
        };
        assert_eq!(cache.get(other_position), None);
    }

    #[test]
    fn no_pasa_de_8_y_pisa_la_mas_vieja() {
        let mut cache = RecommendationsCache::new();

        for champion in 1..=10 {
            cache.insert(key(champion), RecommendedRunes::new());
        }

        assert_eq!(cache.len(), MAX_CACHED_RECOMMENDATIONS);
        assert_eq!(cache.get(key(1)), None);
        assert_eq!(cache.get(key(2)), None);
        assert_eq!(cache.get(key(3)), Some(RecommendedRunes::new()));
        assert_eq!(cache.get(key(10)), Some(RecommendedRunes::new()));
    }

    #[test]
    fn la_misma_combinacion_se_reemplaza_sin_ocupar_otro_lugar() {
        let mut cache = RecommendationsCache::new();

        cache.insert(key(80), RecommendedRunes::new());
        cache.insert(key(80), one_page());

        assert_eq!(cache.len(), 1);
        assert_eq!(cache.get(key(80)), Some(one_page()));
    }

    #[test]
    fn al_vaciarla_no_queda_nada() {
        let mut cache = RecommendationsCache::new();
        cache.insert(key(80), one_page());

        cache.clear();

        assert!(cache.is_empty());
        assert_eq!(cache.get(key(80)), None);
    }
}
