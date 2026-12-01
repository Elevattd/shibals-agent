//! El nombre con que esta PC se presenta al server (el que ve el dueño al confirmar).

/// Variable de Windows con el nombre de la PC.
const COMPUTER_NAME_VAR: &str = "COMPUTERNAME";

/// Nombre si Windows no lo da.
const FALLBACK_NAME: &str = "PC";

/// Largo máximo que acepta el server (de 1 a 40 caracteres).
const MAX_CHARS: usize = 40;

/// El nombre de esta PC, ya limpio para mandarlo.
pub fn current() -> String {
    clean(std::env::var(COMPUTER_NAME_VAR).ok().as_deref())
}

/// Sin caracteres de control, sin espacios de más y con el largo que acepta el server.
fn clean(raw: Option<&str>) -> String {
    let cleaned: String = raw
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        FALLBACK_NAME.to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn usa_el_nombre_de_la_pc() {
        assert_eq!(clean(Some("PC-DE-JUAN")), "PC-DE-JUAN");
    }

    #[test]
    fn sin_nombre_usa_pc() {
        assert_eq!(clean(None), "PC");
        assert_eq!(clean(Some("   ")), "PC");
    }

    #[test]
    fn corta_a_40_caracteres_y_saca_los_de_control() {
        assert_eq!(clean(Some(&"a".repeat(60))).chars().count(), 40);
        assert_eq!(clean(Some("PC\r\nX")), "PCX");
    }

    #[test]
    fn cuenta_caracteres_y_no_bytes() {
        let name = "ñ".repeat(45);

        assert_eq!(clean(Some(&name)).chars().count(), 40);
    }
}
