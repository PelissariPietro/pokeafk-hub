//! Comandos chamados pela interface local. Só a webview "ui" pode chamá-los
//! (capabilities/ui.json); as páginas do jogo não chamam comando nenhum.
//!
//! Os comandos são async: rodam fora da thread principal e podem esperar as chamadas de webview.

use crate::accounts;
use crate::state::{clean_nickname, new_profile_id, AccountCfg, AppState, Layout, Shared, Snapshot, MAX_ACCOUNTS};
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
        if st.settings.focused == Some(slot) {
            st.settings.focused = None;
        }
        st.save_settings();
        Some(acc.profile)
    });
    accounts::close_and_wait(&app, slot);
    accounts::apply_layout(&app);
    accounts::debug_log(&app, &format!("conta removida: C{slot}"));
    if let Some(profile) = profile {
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
