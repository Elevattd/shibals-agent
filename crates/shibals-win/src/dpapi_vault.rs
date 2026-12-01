//! El token de la PC, cifrado con DPAPI de Windows.
//!
//! `CryptProtectData` ata el cifrado al usuario de Windows que lo guardó: el archivo
//! `%LOCALAPPDATA%\Shibals\device.bin` no sirve copiado a otra PC ni leído por otro usuario. Sin
//! contraseña que guardar: la clave la maneja Windows.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::ptr;

use shibals_core::ports::{TokenVault, VaultError};
use shibals_domain::device_token::DeviceToken;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows::core::w;
use zeroize::Zeroizing;

use crate::error::WinError;

/// Tope de lo que se lee del archivo: un token cifrado mide unos 300 bytes.
const MAX_FILE_BYTES: u64 = 4_096;

/// Entropía adicional: ata el cifrado a esta app (otro programa del mismo usuario que llame a
/// DPAPI sin conocerla no puede abrir el archivo). No es un secreto: va en el binario.
const ENTROPY: &[u8] = b"shibals-agent/device-token/v1";

/// Un `CRYPT_INTEGER_BLOB` que apunta a estos bytes (solo para pasarlos a DPAPI).
fn blob_of(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB, WinError> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len()).map_err(|_| WinError::BlobTooLarge)?,
        pbData: bytes.as_ptr().cast_mut(),
    })
}

/// Copia los bytes de un blob que devolvió DPAPI y libera el original con `LocalFree`.
///
/// # Safety
///
/// `blob` tiene que ser una salida válida de `CryptProtectData` o `CryptUnprotectData`: `pbData`
/// apunta a `cbData` bytes reservados con `LocalAlloc`, que nadie más libera.
unsafe fn take_blob(blob: CRYPT_INTEGER_BLOB) -> Zeroizing<Vec<u8>> {
    if blob.pbData.is_null() {
        return Zeroizing::new(Vec::new());
    }
    // SAFETY: por el contrato de la función, `pbData` apunta a `cbData` bytes válidos.
    let copied = unsafe { std::slice::from_raw_parts(blob.pbData, blob.cbData as usize) }.to_vec();
    // SAFETY: la memoria la reservó DPAPI con `LocalAlloc` y es la primera y única vez que se
    // libera. Antes de soltarla se borra: puede ser el token en claro.
    unsafe {
        ptr::write_bytes(blob.pbData, 0, blob.cbData as usize);
        // `LocalFree` devuelve el handle si falló; no hay nada útil que hacer con él.
        let _ = LocalFree(Some(HLOCAL(blob.pbData.cast())));
    }
    Zeroizing::new(copied)
}

/// Cifra con DPAPI, ligado al usuario actual de Windows.
///
/// # Errors
///
/// [`WinError`] si Windows rechaza el pedido.
pub fn protect(plain: &[u8]) -> Result<Vec<u8>, WinError> {
    let input = blob_of(plain)?;
    let entropy = blob_of(ENTROPY)?;
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: `input` y `entropy` apuntan a bytes vivos durante la llamada, `output` es una
    // estructura vacía que DPAPI llena, y `CRYPTPROTECT_UI_FORBIDDEN` evita cualquier diálogo.
    unsafe {
        CryptProtectData(
            &raw const input,
            w!("Shibals"),
            Some(&raw const entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &raw mut output,
        )
    }
    .map_err(|source| WinError::api("CryptProtectData", source))?;
    // SAFETY: `output` lo acaba de llenar `CryptProtectData` con éxito.
    let sealed = unsafe { take_blob(output) };
    Ok(sealed.to_vec())
}

/// Descifra lo que cifró [`protect`] para este usuario de Windows.
///
/// # Errors
///
/// [`WinError`] si el contenido no es de este usuario o está dañado.
pub fn unprotect(sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>, WinError> {
    let input = blob_of(sealed)?;
    let entropy = blob_of(ENTROPY)?;
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: igual que en `protect`: entradas vivas, salida vacía, sin diálogos.
    unsafe {
        CryptUnprotectData(
            &raw const input,
            None,
            Some(&raw const entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &raw mut output,
        )
    }
    .map_err(|source| WinError::api("CryptUnprotectData", source))?;
    // SAFETY: `output` lo acaba de llenar `CryptUnprotectData` con éxito.
    Ok(unsafe { take_blob(output) })
}

/// Guarda el token en un archivo cifrado con DPAPI.
#[derive(Debug, Clone)]
pub struct DpapiVault {
    path: PathBuf,
}

impl DpapiVault {
    /// Bóveda en este archivo (por ejemplo `%LOCALAPPDATA%\Shibals\device.bin`). La carpeta se
    /// crea al guardar.
    #[must_use]
    pub const fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// El archivo de la bóveda.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl TokenVault for DpapiVault {
    fn load(&self) -> Result<Option<DeviceToken>, VaultError> {
        let sealed = match read_capped(&self.path) {
            Ok(Some(sealed)) => sealed,
            Ok(None) => return Ok(None),
            Err(error) => {
                tracing::warn!(%error, "no se pudo leer el archivo del token");
                return Err(VaultError::Io);
            }
        };
        let plain = unprotect(&sealed).map_err(|error| {
            tracing::warn!(%error, "no se pudo descifrar el token guardado");
            VaultError::Corrupt
        })?;
        let text = String::from_utf8(plain.to_vec()).map_err(|_| VaultError::Corrupt)?;
        DeviceToken::new(text)
            .map(Some)
            .map_err(|_| VaultError::Corrupt)
    }

    fn save(&self, token: &DeviceToken) -> Result<(), VaultError> {
        let sealed = protect(token.expose().as_bytes()).map_err(|error| {
            tracing::error!(%error, "no se pudo cifrar el token");
            VaultError::Io
        })?;
        write_atomically(&self.path, &sealed).map_err(|error| {
            tracing::error!(%error, "no se pudo guardar el token");
            VaultError::Io
        })
    }

    fn clear(&self) -> Result<(), VaultError> {
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => {
                tracing::warn!(%error, "no se pudo borrar el token");
                Err(VaultError::Io)
            }
        }
    }
}

/// Lee el archivo entero con tope de tamaño; `None` si no existe.
fn read_capped(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if metadata.len() > MAX_FILE_BYTES {
        return Err(std::io::Error::new(
            ErrorKind::InvalidData,
            "el archivo del token es demasiado grande",
        ));
    }
    fs::read(path).map(Some)
}

/// Escribe a un archivo temporal y lo renombra: un corte a mitad de camino no deja el token
/// guardado a medias.
fn write_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, bytes)?;
    fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use shibals_core::ports::{TokenVault, VaultError};
    use shibals_domain::device_token::DeviceToken;

    use super::{DpapiVault, protect, unprotect};

    fn scratch_vault(name: &str) -> (DpapiVault, PathBuf) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("shibals-vault-{name}-{nanos}"));
        (DpapiVault::new(dir.join("device.bin")), dir)
    }

    fn token(raw: &str) -> DeviceToken {
        DeviceToken::new(raw.to_owned()).unwrap()
    }

    #[test]
    fn cifra_y_descifra_con_dpapi() {
        let sealed = protect(b"hola mundo").unwrap();

        assert_ne!(sealed, b"hola mundo");
        assert_eq!(unprotect(&sealed).unwrap().as_slice(), b"hola mundo");
    }

    #[test]
    fn guarda_y_vuelve_a_leer_el_token() {
        let (vault, dir) = scratch_vault("roundtrip");

        vault.save(&token("tok-abc_123")).unwrap();

        assert_eq!(vault.load().unwrap().unwrap().expose(), "tok-abc_123");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn el_archivo_no_tiene_el_token_en_claro() {
        let (vault, dir) = scratch_vault("opaco");

        vault.save(&token("token-secreto-que-no-se-ve")).unwrap();

        let bytes = std::fs::read(vault.path()).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains("token-secreto"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sin_archivo_la_pc_no_esta_vinculada() {
        let (vault, _dir) = scratch_vault("vacio");

        assert!(vault.load().unwrap().is_none());
    }

    #[test]
    fn un_archivo_dañado_no_se_descifra() {
        let (vault, dir) = scratch_vault("danado");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(vault.path(), b"esto no lo cifro DPAPI").unwrap();

        assert_eq!(vault.load().unwrap_err(), VaultError::Corrupt);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn un_archivo_gigante_no_se_lee() {
        let (vault, dir) = scratch_vault("gigante");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(vault.path(), vec![0_u8; 10_000]).unwrap();

        assert_eq!(vault.load().unwrap_err(), VaultError::Io);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn borrar_deja_la_pc_sin_vincular_y_no_falla_si_no_hay_archivo() {
        let (vault, dir) = scratch_vault("borrar");
        vault.save(&token("tok")).unwrap();

        vault.clear().unwrap();
        vault.clear().unwrap();

        assert!(vault.load().unwrap().is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn guardar_de_nuevo_reemplaza_el_token() {
        let (vault, dir) = scratch_vault("reemplazo");
        vault.save(&token("viejo")).unwrap();

        vault.save(&token("nuevo")).unwrap();

        assert_eq!(vault.load().unwrap().unwrap().expose(), "nuevo");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
