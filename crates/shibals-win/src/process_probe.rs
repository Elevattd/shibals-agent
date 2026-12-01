//! Respaldo para encontrar el cliente cuando no se conoce su carpeta: buscar el proceso con
//! `CreateToolhelp32Snapshot` (microsegundos, sin lanzar PowerShell ni nada) y sacar la
//! carpeta de su ejecutable.

use std::path::PathBuf;

use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::PWSTR;

use crate::error::WinError;
use crate::handle_guard::HandleGuard;

/// Tope de procesos que se recorren (ningún `loop` sin tope).
const MAX_PROCESSES: usize = 4096;

/// Largo máximo de una ruta de ejecutable que se acepta (rutas largas de Windows).
const MAX_IMAGE_PATH: usize = 32_768;

/// La carpeta del ejecutable del primer proceso con este nombre (sin distinguir mayúsculas),
/// o `None` si no está corriendo.
///
/// # Errors
///
/// [`WinError`] si Windows no deja listar los procesos o leer la ruta del ejecutable.
pub fn find_process_dir(exe_name: &str) -> Result<Option<PathBuf>, WinError> {
    let Some(pid) = find_pid(exe_name)? else {
        return Ok(None);
    };
    let image = image_path(pid)?;
    Ok(image.parent().map(PathBuf::from))
}

fn find_pid(exe_name: &str) -> Result<Option<u32>, WinError> {
    // SAFETY: pedir una foto de los procesos no toca memoria nuestra; el HANDLE que devuelve
    // queda a cargo del guard, que lo cierra.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
        .map_err(|source| WinError::api("CreateToolhelp32Snapshot", source))?;
    let snapshot = HandleGuard::new(snapshot);
    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).unwrap_or(u32::MAX),
        ..PROCESSENTRY32W::default()
    };
    // SAFETY: el HANDLE es una foto válida y `entry` es un PROCESSENTRY32W con `dwSize`
    // inicializado, como pide la función; vive durante toda la llamada.
    if unsafe { Process32FirstW(snapshot.get(), &raw mut entry) }.is_err() {
        return Ok(None);
    }
    for _ in 0..MAX_PROCESSES {
        if exe_name_matches(&entry.szExeFile, exe_name) {
            return Ok(Some(entry.th32ProcessID));
        }
        // SAFETY: mismas condiciones que `Process32FirstW`. Un error significa "no hay más".
        if unsafe { Process32NextW(snapshot.get(), &raw mut entry) }.is_err() {
            return Ok(None);
        }
    }
    Ok(None)
}

fn image_path(pid: u32) -> Result<PathBuf, WinError> {
    // SAFETY: abrir un proceso por PID con permiso de solo consulta no toca memoria nuestra;
    // el HANDLE queda a cargo del guard.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
        .map_err(|source| WinError::api("OpenProcess", source))?;
    let process = HandleGuard::new(process);
    let mut buffer = vec![0_u16; MAX_IMAGE_PATH];
    let mut length = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
    // SAFETY: `buffer` tiene `length` u16 escribibles y vive durante toda la llamada; la
    // función escribe a lo sumo `length` caracteres y deja en `length` cuántos escribió.
    unsafe {
        QueryFullProcessImageNameW(
            process.get(),
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &raw mut length,
        )
    }
    .map_err(|source| WinError::api("QueryFullProcessImageNameW", source))?;
    let written = usize::try_from(length).unwrap_or(0);
    let path = buffer.get(..written).unwrap_or_default();
    Ok(PathBuf::from(String::from_utf16_lossy(path)))
}

/// Compara el nombre (UTF-16 terminado en 0) de la foto con el buscado, sin mayúsculas.
fn exe_name_matches(raw: &[u16], wanted: &str) -> bool {
    let length = raw.iter().position(|&unit| unit == 0).unwrap_or(raw.len());
    let name = raw.get(..length).unwrap_or_default();
    String::from_utf16_lossy(name).eq_ignore_ascii_case(wanted)
}

#[cfg(test)]
mod tests {
    use super::{exe_name_matches, find_process_dir};

    fn utf16(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0, 0, 0]).collect()
    }

    #[test]
    fn compara_el_nombre_sin_mayusculas_hasta_el_cero() {
        assert!(exe_name_matches(
            &utf16("LeagueClientUx.exe"),
            "leagueclientux.exe"
        ));
        assert!(!exe_name_matches(
            &utf16("LeagueClient.exe"),
            "LeagueClientUx.exe"
        ));
    }

    #[test]
    fn un_nombre_sin_cero_final_no_rompe() {
        let raw: Vec<u16> = "a.exe".encode_utf16().collect();

        assert!(exe_name_matches(&raw, "a.exe"));
    }

    #[test]
    fn encuentra_la_carpeta_de_un_proceso_que_seguro_corre() {
        let dir = find_process_dir("explorer.exe").unwrap();

        assert!(dir.is_some_and(|dir| dir.is_dir()));
    }

    #[test]
    fn un_proceso_que_no_corre_es_none() {
        assert_eq!(find_process_dir("no-existe-shibals.exe").unwrap(), None);
    }
}
