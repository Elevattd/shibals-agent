//! Arrancar con Windows instalado con el instalador: el valor `Shibals` de
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, con la ruta del `.exe` **entre
//! comillas**.
//!
//! Lo escribe el instalador al instalar (activado por defecto) y lo borra el desinstalador; el
//! menú de la bandeja lo prende y lo apaga. Es el mismo nombre que borra el desinstalador de
//! Tauri, y solo toca `HKCU`: nunca pide permisos de administrador.

use std::path::Path;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{HSTRING, w};

use crate::error::WinError;

/// Largo máximo de la ruta del `.exe` (las rutas largas de Windows llegan a 32 767).
const MAX_PATH_CHARS: usize = 32_767;

/// El valor que se guarda: la ruta del `.exe` entre comillas, así una carpeta con espacios
/// (`C:\Users\Juan Pérez\…`) no se interpreta como otro programa.
#[must_use]
pub fn run_command(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

/// Si el arranque con Windows está activado (existe el valor, apunte adonde apunte).
///
/// # Errors
///
/// [`WinError::Api`] si Windows no deja leer el registro.
pub fn is_enabled() -> Result<bool, WinError> {
    let mut size = 0_u32;
    // SAFETY: la clave raíz es una constante; la subclave y el valor son literales terminados en
    // nulo; no se pide el dato (puntero nulo) y `size` vive durante la llamada.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
            w!("Shibals"),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&raw mut size),
        )
    };
    match result {
        WIN32_ERROR(0) => Ok(true),
        ERROR_FILE_NOT_FOUND => Ok(false),
        error => Err(WinError::api("RegGetValueW", error.into())),
    }
}

/// Activa el arranque con Windows para este `.exe`.
///
/// # Errors
///
/// [`WinError::PathTooLong`] si la ruta no entra, o [`WinError::Api`] si Windows no deja
/// escribir el registro.
pub fn enable(exe: &Path) -> Result<(), WinError> {
    let command = run_command(exe);
    if command.chars().count() > MAX_PATH_CHARS {
        return Err(WinError::PathTooLong);
    }
    let value = HSTRING::from(command);
    // `REG_SZ` se guarda en UTF-16 con el nulo final incluido en el tamaño.
    let bytes = value
        .len()
        .checked_add(1)
        .and_then(|chars| chars.checked_mul(2))
        .and_then(|bytes| u32::try_from(bytes).ok())
        .ok_or(WinError::PathTooLong)?;
    // SAFETY: `value` es un `HSTRING` vivo, terminado en nulo, de `bytes` bytes contando el nulo;
    // la subclave y el nombre son literales terminados en nulo.
    let result = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
            w!("Shibals"),
            REG_SZ.0,
            Some(value.as_ptr().cast()),
            bytes,
        )
    };
    result
        .ok()
        .map_err(|error| WinError::api("RegSetKeyValueW", error))
}

/// Desactiva el arranque con Windows. Si ya estaba desactivado, no hace nada.
///
/// # Errors
///
/// [`WinError::Api`] si Windows no deja borrar el valor.
pub fn disable() -> Result<(), WinError> {
    // SAFETY: la clave raíz es una constante; la subclave y el nombre son literales terminados en
    // nulo.
    let result = unsafe {
        RegDeleteKeyValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
            w!("Shibals"),
        )
    };
    match result {
        WIN32_ERROR(0) | ERROR_FILE_NOT_FOUND => Ok(()),
        error => Err(WinError::api("RegDeleteKeyValueW", error.into())),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::run_command;

    #[test]
    fn la_ruta_va_entre_comillas_aunque_tenga_espacios() {
        assert_eq!(
            run_command(Path::new(
                r"C:\Users\Juan Pérez\AppData\Local\Shibals\Shibals.exe"
            )),
            r#""C:\Users\Juan Pérez\AppData\Local\Shibals\Shibals.exe""#
        );
    }
}
