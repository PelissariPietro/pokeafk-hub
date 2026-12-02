//! Comandos chamados pela interface local. Só a webview "ui" pode chamá-los
//! (capabilities/ui.json); as páginas do jogo não chamam comando nenhum.
//!
//! Os comandos são async: rodam fora da thread principal e podem esperar as chamadas de webview.

use crate::accounts;
use crate::state::{
    clean_nickname, icon_format, new_profile_id, valid_icon_name, AccountCfg, AppState, Layout, Shared, Snapshot, Theme, GAME_SCALES,
    ICON_MAX_BYTES, MAX_ACCOUNTS,
};
use tauri::{AppHandle, Manager};

type CmdResult<T = ()> = Result<T, String>;

const LIMIT_MSG: &str = "O pokeAFK permite até 4 contas por IP.";

fn with_state<T>(app: &AppHandle, f: impl FnOnce(&mut AppState) -> T) -> T {
    let st = app.state::<Shared>();
    let mut st = st.0.lock().unwrap();
    f(&mut st)
}

fn valid_slot(slot: u8) -> CmdResult<u8> {
    if (1..=MAX_ACCOUNTS).contains(&slot) {
        Ok(slot)
    } else {
        Err("Vaga inválida.".into())
    }
}

fn existing_slot(app: &AppHandle, slot: u8) -> CmdResult<u8> {
    let slot = valid_slot(slot)?;
    if with_state(app, |st| st.account(slot).is_some()) {
        Ok(slot)
    } else {
        Err("Não há conta nessa vaga.".into())
    }
}

#[tauri::command]
pub async fn get_state(app: AppHandle) -> Snapshot {
    accounts::debug_log(&app, "interface conectada (get_state)");
    with_state(&app, |st| st.snapshot())
}

/// Adiciona uma conta numa vaga livre e abre o jogo no quadro dela. Devolve a vaga usada.
#[tauri::command]
pub async fn add_account(app: AppHandle, slot: Option<u8>, nickname: String, muted: bool) -> CmdResult<u8> {
    let slot = with_state(&app, |st| -> CmdResult<u8> {
        if st.settings.accounts.len() >= MAX_ACCOUNTS as usize {
            return Err(LIMIT_MSG.into());
        }
        let slot = match slot {
            Some(s) => valid_slot(s)?,
            None => st.free_slot().ok_or(LIMIT_MSG)?,
        };
        if st.account(slot).is_some() {
            return Err(format!("A vaga C{slot} já tem uma conta."));
        }
        let mut in_use: Vec<String> = st.settings.accounts.iter().map(|a| a.profile.clone()).collect();
        in_use.extend(st.settings.pending_profile_removals.iter().cloned());
        st.settings.accounts.push(AccountCfg {
            slot,
            nickname: clean_nickname(&nickname, slot),
            profile: new_profile_id(&in_use),
            muted,
            icon: None,
        });
        st.settings.accounts.sort_by_key(|a| a.slot);
        if st.settings.layout == Layout::Foco {
            st.settings.focused = Some(slot);
        }
        st.save_settings();
        Ok(slot)
    })?;
    accounts::debug_log(&app, &format!("conta adicionada: C{slot}"));
    accounts::open_account(&app, slot).map_err(|e| e.to_string())?;
    accounts::apply_layout(&app);
    Ok(slot)
}

#[tauri::command]
pub async fn rename_account(app: AppHandle, slot: u8, nickname: String) -> CmdResult {
    let slot = existing_slot(&app, slot)?;
    with_state(&app, |st| {
        if let Some(a) = st.account_mut(slot) {
            a.nickname = clean_nickname(&nickname, slot);
        }
        st.save_settings();
    });
    accounts::emit_state(&app);
    Ok(())
}

/// Remove a conta da vaga: fecha o quadro e apaga o perfil (login salvo) desta vaga.
/// A conta no jogo não é afetada.
#[tauri::command]
pub async fn remove_account(app: AppHandle, slot: u8) -> CmdResult {
    let slot = existing_slot(&app, slot)?;
    let profile = with_state(&app, |st| {
        let pos = st.settings.accounts.iter().position(|a| a.slot == slot)?;
        let acc = st.settings.accounts.remove(pos);
        st.runtime.remove(&slot);
        st.game_sizes.remove(&slot);
        st.zooms.remove(&slot);
        st.shown.remove(&slot);
        if st.settings.focused == Some(slot) {
            st.settings.focused = None;
        }
        st.save_settings();
        let icon = acc.icon.filter(|n| valid_icon_name(n)).and_then(|n| st.icons_dir().map(|d| d.join(n)));
        Some((acc.profile, icon))
    });
    accounts::close_and_wait(&app, slot);
    accounts::apply_layout(&app);
    accounts::debug_log(&app, &format!("conta removida: C{slot}"));
    if let Some((profile, icon)) = profile {
        if let Some(path) = icon {
            let _ = std::fs::remove_file(path);
        }
        let app2 = app.clone();
        std::thread::spawn(move || accounts::remove_profile_with_retry(&app2, profile, 10));
    }
    Ok(())
}

/// "Sair da conta": apaga o login salvo nesta vaga e volta o jogo para a tela de entrada.
#[tauri::command]
pub async fn logout_account(app: AppHandle, slot: u8) -> CmdResult {
    let slot = existing_slot(&app, slot)?;
    accounts::logout_account(&app, slot)
}

#[tauri::command]
pub async fn set_muted(app: AppHandle, slot: u8, muted: bool) -> CmdResult {
    let slot = existing_slot(&app, slot)?;
    with_state(&app, |st| {
        if let Some(a) = st.account_mut(slot) {
            a.muted = muted;
        }
        st.save_settings();
    });
    accounts::set_muted(&app, slot, muted);
    accounts::emit_state(&app);
    Ok(())
}

#[tauri::command]
pub async fn set_all_muted(app: AppHandle, muted: bool) -> CmdResult {
    let slots = with_state(&app, |st| {
        for a in &mut st.settings.accounts {
            a.muted = muted;
        }
        st.save_settings();
        st.slots()
    });
    for slot in slots {
        accounts::set_muted(&app, slot, muted);
    }
    accounts::emit_state(&app);
    Ok(())
}

#[tauri::command]
pub async fn reload_account(app: AppHandle, slot: u8) -> CmdResult {
    let slot = existing_slot(&app, slot)?;
    accounts::reload_account(&app, slot);
    Ok(())
}

#[tauri::command]
pub async fn reload_all(app: AppHandle) -> CmdResult {
    for slot in with_state(&app, |st| st.slots()) {
        accounts::reload_account(&app, slot);
    }
    Ok(())
}

#[tauri::command]
pub async fn set_layout(app: AppHandle, layout: Layout) -> CmdResult {
    with_state(&app, |st| {
        st.settings.layout = layout;
        st.save_settings();
    });
    accounts::apply_layout(&app);
    Ok(())
}

/// Troca o ícone da conta (ou remove, com `None`). A interface manda a imagem como data URL;
/// o formato é conferido pelos bytes (PNG, JPG, GIF ou WEBP) e o tamanho limitado a 2 MB.
/// O arquivo fica em `<configurações>/icones` e só aparece no Hub. Devolve o nome novo.
#[tauri::command]
pub async fn set_account_icon(app: AppHandle, slot: u8, image: Option<String>) -> CmdResult<Option<String>> {
    let slot = existing_slot(&app, slot)?;
    let (dir, profile, old) = with_state(&app, |st| {
        let acc = st.account(slot);
        (st.icons_dir(), acc.map(|a| a.profile.clone()), acc.and_then(|a| a.icon.clone()))
    });
    let dir = dir.ok_or("Pasta de configurações indisponível.")?;
    let profile = profile.ok_or("Não há conta nessa vaga.")?;
    let new_name = match image {
        None => None,
        Some(data_url) => {
            let bytes = decode_data_url(&data_url)?;
            let (ext, _) = icon_format(&bytes).ok_or("Use uma imagem PNG, JPG, GIF ou WEBP.")?;
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            let name = format!("{profile}-{stamp}.{ext}");
            std::fs::create_dir_all(&dir).map_err(|e| format!("Não foi possível salvar o ícone: {e}"))?;
            std::fs::write(dir.join(&name), &bytes).map_err(|e| format!("Não foi possível salvar o ícone: {e}"))?;
            Some(name)
        }
    };
    with_state(&app, |st| {
        if let Some(a) = st.account_mut(slot) {
            a.icon = new_name.clone();
        }
        st.save_settings();
    });
    if let Some(old) = old.filter(|n| valid_icon_name(n)) {
        let _ = std::fs::remove_file(dir.join(old));
    }
    accounts::emit_state(&app);
    Ok(new_name)
}

fn decode_data_url(data_url: &str) -> CmdResult<Vec<u8>> {
    use base64::Engine;
    if data_url.len() > ICON_MAX_BYTES / 3 * 4 + 1024 {
        return Err("A imagem passa de 2 MB.".into());
    }
    let (_, b64) = data_url.split_once(";base64,").ok_or("Imagem inválida.")?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64.trim()).map_err(|_| "Imagem inválida.")?;
    if bytes.len() > ICON_MAX_BYTES {
        return Err("A imagem passa de 2 MB.".into());
    }
    Ok(bytes)
}

/// Imagem do ícone da conta como data URL (a interface pede só quando o nome muda).
#[tauri::command]
pub async fn get_account_icon(app: AppHandle, slot: u8) -> CmdResult<Option<String>> {
    use base64::Engine;
    let slot = existing_slot(&app, slot)?;
    let (dir, icon) = with_state(&app, |st| (st.icons_dir(), st.account(slot).and_then(|a| a.icon.clone())));
    let (Some(dir), Some(name)) = (dir, icon.filter(|n| valid_icon_name(n))) else { return Ok(None) };
    let Ok(bytes) = std::fs::read(dir.join(name)) else { return Ok(None) };
    let Some((_, mime)) = icon_format(&bytes) else { return Ok(None) };
    Ok(Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))))
}

/// Aparência do Hub: "escuro" (padrão) ou "claro". Não muda o tema do jogo, que tem o dele.
#[tauri::command]
pub async fn set_theme(app: AppHandle, theme: Theme) -> CmdResult {
    with_state(&app, |st| {
        st.settings.theme = theme;
        st.save_settings();
    });
    accounts::apply_theme(&app);
    accounts::emit_state(&app);
    Ok(())
}

/// Escala do jogo nos quadros: 0 = Auto (ajusta ao tamanho do quadro), ou 100, 80 ou 67 (%).
#[tauri::command]
pub async fn set_game_scale(app: AppHandle, scale: u16) -> CmdResult {
    if !GAME_SCALES.contains(&scale) {
        return Err("Escala inválida.".into());
    }
    with_state(&app, |st| {
        st.settings.game_scale = scale;
        st.save_settings();
    });
    accounts::apply_layout(&app);
    Ok(())
}

#[tauri::command]
pub async fn focus_account(app: AppHandle, slot: u8) -> CmdResult {
    let slot = valid_slot(slot)?;
    accounts::focus_account(&app, slot)
}

/// Um diálogo ou menu da interface abriu (ou fechou). Enquanto estiver aberto, os quadros do
/// jogo saem da tela para não cobri-lo; o jogo continua rodando.
#[tauri::command]
pub async fn set_overlay(app: AppHandle, open: bool) -> CmdResult {
    let changed = with_state(&app, |st| {
        let changed = st.overlay != open;
        st.overlay = open;
        changed
    });
    if changed {
        accounts::apply_layout(&app);
    }
    Ok(())
}
