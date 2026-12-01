//! Dónde está instalado el cliente de LoL.
//!
//! Riot lo anota en `%ProgramData%\Riot Games\Metadata\league_of_legends.live\
//! league_of_legends.live.product_settings.yaml` (`product_install_full_path`). Puede estar en
//! `D:/Riot Games/League of Legends`, no en el valor por defecto: por eso se lee
//! ese archivo primero.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Variable de entorno de Windows con la carpeta `ProgramData`.
const PROGRAM_DATA_VAR: &str = "ProgramData";

/// Archivo de Riot con la carpeta de instalación, relativo a `ProgramData`.
const PRODUCT_SETTINGS: &str =
    r"Riot Games\Metadata\league_of_legends.live\league_of_legends.live.product_settings.yaml";

/// Clave del YAML con la carpeta de instalación (de primer nivel, sin sangría).
const INSTALL_PATH_KEY: &str = "product_install_full_path:";

/// Carpeta que propone el instalador de Riot, por si no se pudo leer el YAML.
const DEFAULT_INSTALL_DIR: &str = r"C:\Riot Games\League of Legends";

/// Tope de lectura del YAML (el real mide ~1 KB).
const MAX_SETTINGS_BYTES: u64 = 65_536;

/// Busca la carpeta de instalación: la del YAML de Riot si existe, si no la de por defecto si
/// existe. `None` si no aparece ninguna (el agente pasa al respaldo por procesos).
#[must_use]
pub fn find_install_dir() -> Option<PathBuf> {
    from_product_settings().or_else(default_install_dir)
}

/// Saca la carpeta de instalación del YAML de Riot, sin un parser de YAML: es una sola clave
/// de primer nivel con un texto entre comillas.
#[must_use]
pub fn parse_install_path(settings: &str) -> Option<&str> {
    let value = settings
        .lines()
        .find_map(|line| line.strip_prefix(INSTALL_PATH_KEY))?;
    let path = value.trim().trim_matches('"');
    (!path.is_empty()).then_some(path)
}

fn from_product_settings() -> Option<PathBuf> {
    let program_data = std::env::var_os(PROGRAM_DATA_VAR)?;
    let settings = read_capped(&Path::new(&program_data).join(PRODUCT_SETTINGS))?;
    let dir = PathBuf::from(parse_install_path(&settings)?);
    existing_dir(dir)
}

fn default_install_dir() -> Option<PathBuf> {
    existing_dir(PathBuf::from(DEFAULT_INSTALL_DIR))
}

fn existing_dir(dir: PathBuf) -> Option<PathBuf> {
    dir.is_dir().then_some(dir)
}

fn read_capped(path: &Path) -> Option<String> {
    let mut text = String::new();
    let read =
        File::open(path).and_then(|file| file.take(MAX_SETTINGS_BYTES).read_to_string(&mut text));
    if let Err(error) = read {
        tracing::debug!(%error, "no se pudo leer el product_settings.yaml de Riot");
        return None;
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::parse_install_path;

    const SETTINGS: &str = "auto_patching_enabled_by_player: false\n\
        locale_data:\n    default_locale: \"es_MX\"\n\
        product_install_full_path: \"D:/Riot Games/League of Legends\"\n\
        product_install_root: \"D:/Riot Games\"\n";

    #[test]
    fn lee_la_carpeta_de_instalacion_del_yaml_de_riot() {
        assert_eq!(
            parse_install_path(SETTINGS),
            Some("D:/Riot Games/League of Legends")
        );
    }

    #[test]
    fn ignora_la_clave_si_esta_anidada() {
        let nested = "settings:\n    product_install_full_path: \"X:/otra\"\n";

        assert_eq!(parse_install_path(nested), None);
    }

    #[test]
    fn sin_la_clave_o_con_valor_vacio_no_hay_carpeta() {
        assert_eq!(parse_install_path("locale: \"es_AR\"\n"), None);
        assert_eq!(
            parse_install_path("product_install_full_path: \"\"\n"),
            None
        );
    }

    proptest! {
        #[test]
        fn ningun_yaml_al_azar_lo_hace_entrar_en_panico(settings in "\\PC{0,500}") {
            let _ = parse_install_path(&settings);
        }
    }
}
