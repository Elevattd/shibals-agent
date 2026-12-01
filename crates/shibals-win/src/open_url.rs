//! Abrir una página web en el navegador por defecto (la vinculación).

use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

use crate::error::WinError;

/// `ShellExecute` devuelve un valor mayor a 32 si anduvo.
const SHELL_EXECUTE_MIN_SUCCESS: isize = 32;

/// Largo máximo de la URL que se abre.
const MAX_URL_CHARS: usize = 2_048;

/// Si es una URL que se puede abrir sin riesgo: solo `http` o `https`, ASCII visible y sin
/// espacios. Con `ShellExecute` cualquier otra cosa (una ruta, `file:`, un `.exe`) ejecutaría un
/// programa.
#[must_use]
pub fn is_openable(url: &str) -> bool {
    url.len() <= MAX_URL_CHARS
        && (url.starts_with("https://") || url.starts_with("http://"))
        && url.chars().all(|c| c.is_ascii_graphic())
}

/// Abre la URL en el navegador por defecto.
///
/// # Errors
///
/// [`WinError::UnsafeUrl`] si no es `http(s)`, o [`WinError::OpenUrl`] si Windows no pudo abrirla.
pub fn open_url(url: &str) -> Result<(), WinError> {
    if !is_openable(url) {
        return Err(WinError::UnsafeUrl);
    }
    let target = HSTRING::from(url);
    // SAFETY: `target` es un `HSTRING` vivo (terminado en nulo) durante la llamada; el verbo es
    // un literal; el resto de los punteros son nulos, que `ShellExecuteW` admite.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = result.0 as isize;
    if code > SHELL_EXECUTE_MIN_SUCCESS {
        Ok(())
    } else {
        Err(WinError::OpenUrl(code))
    }
}

#[cfg(test)]
mod tests {
    use super::is_openable;

    #[test]
    fn acepta_http_y_https() {
        assert!(is_openable(
            "https://shibals.example.com/vincular?code=K7Q-4MZ"
        ));
        assert!(is_openable("http://localhost:5190/vincular?code=K7Q-4MZ"));
    }

    #[test]
    fn rechaza_todo_lo_que_ejecutaria_un_programa() {
        for url in [
            "calc.exe",
            r"C:\Windows\System32\calc.exe",
            "file:///c:/windows/system32/calc.exe",
            "javascript:alert(1)",
            "ms-msdt:/id PCWDiagnostic",
            "https://x.com/a b",
            "https://x.com/\r\nX: 1",
            "",
        ] {
            assert!(!is_openable(url), "{url}");
        }
    }
}
