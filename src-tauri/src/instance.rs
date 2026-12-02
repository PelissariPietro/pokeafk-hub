//! Uma instância do Hub por pasta de dados. Dois Hubs abrindo a mesma pasta disputariam o
//! navegador do WebView2 (o segundo abria em branco). As cópias de teste usam outra pasta
//! (`POKEAFK_HUB_PROFILE_DIR`) e por isso podem rodar ao lado do Hub do usuário.
//!
//! - Já existe um Hub aberto nesta pasta: traz a janela dele para a frente e sai.
//! - O anterior ainda está fechando (janela oculta, esperando o navegador terminar): espera ele
//!   sair (até 20 s) e segue.

use std::path::{Path, PathBuf};

const IDENTIFIER: &str = "local.pokeafkhub.desktop";
#[cfg(windows)]
const WINDOW_TITLE: &str = "PokeAFK Hub";

fn data_dir() -> Option<PathBuf> {
    crate::accounts::profile_dir().or_else(|| std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(IDENTIFIER)))
}

/// Nome curto e estável para a pasta (FNV-1a de 64 bits do caminho em minúsculas).
fn key(dir: &Path) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in dir.to_string_lossy().to_lowercase().bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// `true`: pode seguir abrindo. `false`: já havia um Hub aberto nesta pasta (a janela dele
/// foi trazida para a frente) e este deve sair.
pub fn acquire() -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::core::HSTRING;
        use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, WAIT_ABANDONED, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};

        let Some(dir) = data_dir() else { return true };
        let name = HSTRING::from(format!("Local\\PokeAFKHub-{}", key(&dir)));
        // Pede a posse já na criação: ela é desta thread (a principal) até o processo sair.
        let Ok(mutex) = CreateMutexW(None, true, &name) else { return true };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let other = std::fs::read_to_string(dir.join("hub.pid")).ok().and_then(|s| s.trim().parse::<u32>().ok());
            if other.map(|pid| focus_window(pid)).unwrap_or(false) {
                return false;
            }
            // Sem janela visível: o outro está fechando. Espera ele liberar (ou sair).
            let r = WaitForSingleObject(mutex, 20_000);
            if r != WAIT_OBJECT_0 && r != WAIT_ABANDONED {
                return false;
            }
        }
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("hub.pid"), std::process::id().to_string());
        // O mutex fica aberto até o processo terminar (o Windows libera sozinho).
        true
    }
    #[cfg(not(windows))]
    {
        let _ = data_dir().map(|d| key(&d));
        true
    }
}

/// Traz para a frente a janela "PokeAFK Hub" visível do processo `pid`, se houver.
#[cfg(windows)]
unsafe fn focus_window(pid: u32) -> bool {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow, ShowWindow, SW_RESTORE,
    };
    let title = HSTRING::from(WINDOW_TITLE);
    let mut prev = None;
    for _ in 0..64 {
        let Ok(hwnd) = FindWindowExW(None, prev, PCWSTR::null(), &title) else { return false };
        let mut owner = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut owner));
        if owner == pid && IsWindowVisible(hwnd).as_bool() {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
            return true;
        }
        prev = Some(hwnd);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chave_estavel_e_sem_diferenca_de_maiusculas() {
        let a = key(Path::new(r"C:\Users\X\AppData\Local\local.pokeafkhub.desktop"));
        let b = key(Path::new(r"c:\users\x\appdata\local\LOCAL.POKEAFKHUB.DESKTOP"));
        assert_eq!(a, b);
        assert_eq!(a.len(), 16);
        assert_ne!(a, key(Path::new(r"C:\teste\profile")), "pasta de teste é outra instância");
    }
}
