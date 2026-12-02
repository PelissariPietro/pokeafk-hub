//! Webviews: a interface ("ui") e um quadro do jogo por conta ("conta-1" … "conta-4").
//!
//! Cada conta usa um perfil próprio do WebView2 (`profile_identifier`): cookies, armazenamento e
//! cache separados, mas todas as contas no MESMO processo de navegador (não são 4 navegadores).
//!
//! Nada é injetado nas páginas do jogo. O status vem de eventos nativos do WebView2 (início e fim
//! da navegação, título do documento e queda de processo) e o mudo é feito pelo próprio WebView2
//! (`ICoreWebView2_8::SetIsMuted`), fora da página. As páginas do jogo não têm acesso a nenhum
//! comando do app (não há capability para elas).
//!
//! Regra contra travamentos (a mesma do Twitch Watcher): nunca chamar APIs de janela/webview com o
//! Mutex do estado travado. Calcula-se sob o lock, solta-se o lock, e só então se age. As funções
//! que mexem em webviews rodam fora da thread principal (comandos async ou threads próprias).

use crate::layout;
use crate::state::{profile_bytes, zoom_for, Layout, Phase, Rect, Runtime, Shared, Theme, MAX_ACCOUNTS};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tauri::webview::{NewWindowResponse, WebviewBuilder};
use tauri::{AppHandle, Emitter, EventTarget, Manager, Url, WebviewUrl};
use tauri_plugin_opener::OpenerExt;

/// Mesmos argumentos para TODAS as webviews: elas compartilham um único processo de navegador
/// (o WebView2 recusa webviews com argumentos diferentes na mesma pasta de dados).
///
/// Só mantêm os timers e a conexão das páginas em segundo plano funcionando normalmente (sem o
/// estrangulamento do navegador): o pokeAFK é um jogo idle e precisa continuar conectado com o
/// Hub minimizado. O desenho, esse sim, para quando ninguém vê: com o Hub minimizado ou coberto
/// por outras janelas, o navegador marca a página como oculta e o próprio jogo para de desenhar
/// (`visibilitychange` → `sleep()`), como numa aba de fundo do Chrome; a caçada segue no
/// servidor. Não mudam a identificação do navegador nem escondem nada da página.
const BASE_BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,IntensiveWakeUpThrottling \
--disable-background-timer-throttling --disable-renderer-backgrounding";

/// Argumentos finais. A porta de depuração (CDP) existe só em builds de depuração, para os
/// testes automatizados da interface; o executável de release não tem essa opção.
pub fn browser_args() -> &'static str {
    static ARGS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ARGS.get_or_init(|| {
        #[cfg(debug_assertions)]
        if let Some(port) = std::env::var("POKEAFK_HUB_DEVTOOLS_PORT").ok().and_then(|p| p.parse::<u16>().ok()) {
            return format!("{BASE_BROWSER_ARGS} --remote-debugging-port={port}");
        }
        BASE_BROWSER_ARGS.to_string()
    })
}

pub const GAME_URL: &str = "https://pokeafk.io/";

/// Fundo das webviews enquanto a página não pinta (o `ink-900` de cada tema).
pub fn background(theme: Theme) -> tauri::window::Color {
    match theme {
        Theme::Escuro => tauri::window::Color(11, 22, 48, 255),
        Theme::Claro => tauri::window::Color(228, 236, 247, 255),
    }
}

pub fn current_theme(app: &AppHandle) -> Theme {
    let st = app.state::<Shared>();
    let st = st.0.lock().unwrap();
    st.settings.theme
}

/// Aplica o tema à janela (barra de título do Windows) e ao fundo das webviews já abertas.
pub fn apply_theme(app: &AppHandle) {
    let theme = current_theme(app);
    if let Some(window) = app.get_window("main") {
        let _ = window.set_theme(Some(match theme {
            Theme::Escuro => tauri::Theme::Dark,
            Theme::Claro => tauri::Theme::Light,
        }));
    }
    for label in std::iter::once("ui".to_string()).chain((1..=MAX_ACCOUNTS).map(label_for)) {
        if let Some(wv) = app.get_webview(&label) {
            let _ = wv.set_background_color(Some(background(theme)));
        }
    }
}

const DEFAULT_GAME_SIZE: (f64, f64) = (960.0, 600.0);

pub fn game_url() -> Url {
    Url::parse(GAME_URL).expect("URL do jogo válida")
}

pub fn label_for(slot: u8) -> String {
    format!("conta-{slot}")
}

fn host_is(url: &Url, domain: &str) -> bool {
    match url.host_str() {
        Some(h) => h == domain || h.ends_with(&format!(".{domain}")),
        None => false,
    }
}

/// Abre um link no navegador padrão. Só http/https: nada de arquivos locais ou outros esquemas.
pub fn open_external(app: &AppHandle, url: &Url) {
    if matches!(url.scheme(), "http" | "https") {
        let _ = app.opener().open_url(url.as_str(), None::<&str>);
    }
}

/// Telas de login que o jogo usa (Google e Discord). O login do Google passa por mais de um
/// domínio: depois da senha e da verificação em duas etapas, ele grava o cookie em
/// accounts.youtube.com e no domínio do país (ex.: accounts.google.com.br) antes de voltar.
/// Se um desses passos sair do quadro, o login quebra (a sessão fica no perfil da vaga).
pub fn is_login_host(host: &str) -> bool {
    if host == "discord.com" || host.ends_with(".discord.com") {
        return true;
    }
    if matches!(host, "accounts.youtube.com" | "gds.google.com" | "myaccount.google.com") {
        return true;
    }
    match host.strip_prefix("accounts.google.") {
        Some(tld) => is_google_tld(tld),
        None => false,
    }
}

/// Domínios do Google por país: com, xx, com.xx e co.xx (ex.: com.br, de, co.uk).
fn is_google_tld(tld: &str) -> bool {
    let country = |s: &str| s.len() == 2 && s.bytes().all(|b| b.is_ascii_lowercase());
    tld == "com"
        || country(tld)
        || tld.strip_prefix("com.").map(country).unwrap_or(false)
        || tld.strip_prefix("co.").map(country).unwrap_or(false)
}

pub fn is_game_url(url: &Url) -> bool {
    url.scheme() == "https" && host_is(url, "pokeafk.io")
}

/// O que abre dentro do quadro: o próprio jogo e as telas de login que ele usa.
pub fn allowed_in_frame(url: &Url) -> bool {
    match url.scheme() {
        "about" => true,
        "https" => is_game_url(url) || url.host_str().map(is_login_host).unwrap_or(false),
        _ => false,
    }
}

/// Fora do jogo e do login, links https vão para o navegador padrão; o resto é bloqueado.
fn frame_navigation_allowed(app: &AppHandle, url: &Url) -> bool {
    if allowed_in_frame(url) {
        return true;
    }
    // Só o domínio no log: a URL pode levar códigos de login.
    debug_log(app, &format!("fora do quadro: {} (aberto no navegador padrão)", url.host_str().unwrap_or("?")));
    if matches!(url.scheme(), "http" | "https") {
        open_external(app, url);
    }
    false
}

/// Só para testes: com `POKEAFK_HUB_PROFILE_DIR`, configurações, log e dados do navegador ficam
/// nessa pasta, isolados do uso normal.
pub fn profile_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("POKEAFK_HUB_PROFILE_DIR").map(std::path::PathBuf::from)
}

fn webview_data_dir() -> Option<std::path::PathBuf> {
    profile_dir().map(|d| d.join("webview"))
}

pub fn debug_enabled() -> bool {
    std::env::var("POKEAFK_HUB_DEBUG").map(|v| v == "1").unwrap_or(false)
}

/// Pasta do debug.log: `%LOCALAPPDATA%\local.pokeafkhub.desktop` (ou a
/// pasta de teste).
pub fn log_dir(app: &AppHandle) -> Option<std::path::PathBuf> {
    profile_dir().or_else(|| app.path().app_local_data_dir().ok())
}

/// Registro opcional para diagnóstico (só com POKEAFK_HUB_DEBUG=1). Nunca registra conteúdo
/// das páginas do jogo, só eventos do app.
pub fn debug_log(app: &AppHandle, line: &str) {
    if !debug_enabled() {
        return;
    }
    if let Some(dir) = log_dir(app) {
        let _ = std::fs::create_dir_all(&dir);
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("debug.log")) {
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let _ = writeln!(f, "[{ts}] {line}");
        }
    }
}

fn with_profile(builder: WebviewBuilder<tauri::Wry>) -> WebviewBuilder<tauri::Wry> {
    match webview_data_dir() {
        Some(dir) => builder.data_directory(dir),
        None => builder,
    }
}

/// Roda `f` numa thread própria (para não chamar APIs de webview dentro de eventos nativos).
fn later(app: &AppHandle, f: impl FnOnce(&AppHandle) + Send + 'static) {
    let app = app.clone();
    std::thread::spawn(move || f(&app));
}

/// Cria a webview da interface ocupando a janela inteira (os quadros do jogo ficam por cima).
pub fn create_ui(app: &AppHandle) -> tauri::Result<()> {
    let window = app.get_window("main").expect("janela principal");
    let size = window.inner_size()?.to_logical::<f64>(window.scale_factor()?);
    let builder = WebviewBuilder::new("ui", WebviewUrl::App("index.html".into()))
        .additional_browser_args(browser_args())
        .background_color(background(current_theme(app)))
        .on_navigation(|url| url.scheme() == "tauri" || url.host_str() == Some("tauri.localhost"))
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .disable_drag_drop_handler();
    window.add_child(with_profile(builder), tauri::LogicalPosition::new(0.0, 0.0), size)?;
    Ok(())
}

/// Abre o quadro do jogo de uma conta, no perfil WebView2 dela. Começa fora da tela;
/// `apply_layout` posiciona quando a página carrega.
pub fn open_account(app: &AppHandle, slot: u8) -> tauri::Result<()> {
    let label = label_for(slot);
    if app.get_webview(&label).is_some() {
        return Ok(());
    }
    let (profile, muted, size, theme) = {
        let st = app.state::<Shared>();
        let mut st = st.0.lock().unwrap();
        let Some(acc) = st.account(slot) else { return Ok(()) };
        let profile = profile_bytes(&acc.profile);
        let muted = acc.muted;
        let size = st.game_sizes.get(&slot).copied().unwrap_or(DEFAULT_GAME_SIZE);
        st.runtime.insert(slot, Runtime { phase: Phase::Loading, load_started: Some(Instant::now()), ..Default::default() });
        st.shown.remove(&slot); // quadro novo nasce visível
        (profile, muted, size, st.settings.theme)
    };
    let Some(profile) = profile else { return Ok(()) };
    let Some(window) = app.get_window("main") else {
        return Ok(()); // app fechando
    };
    let nav_app = app.clone();
    let popup_app = app.clone();
    let title_app = app.clone();
    // Começa em about:blank: os eventos nativos são ligados antes de o jogo começar a carregar.
    let blank = Url::parse("about:blank").expect("about:blank");
    let builder = WebviewBuilder::new(&label, WebviewUrl::External(blank))
        .profile_identifier(profile)
        .additional_browser_args(browser_args())
        .background_color(background(theme))
        .on_navigation(move |url| frame_navigation_allowed(&nav_app, url))
        .on_new_window(move |url, _| {
            // Pop-up de login (Google/Discord): abre numa janela do próprio WebView2, no perfil
            // desta vaga. No navegador padrão o login quebraria, porque a sessão fica aqui.
            let login_popup = url.scheme() == "https" && url.host_str().map(is_login_host).unwrap_or(false);
            if login_popup {
                debug_log(&popup_app, &format!("C{slot}: janela de login aberta no perfil da vaga ({})", url.host_str().unwrap_or("?")));
                return NewWindowResponse::Allow;
            }
            open_external(&popup_app, &url);
            NewWindowResponse::Deny
        })
        .on_document_title_changed(move |_, title| on_title(&title_app, slot, title));
    let webview = window.add_child(
        with_profile(builder),
        tauri::LogicalPosition::new(layout::OFFSCREEN_X, 0.0),
        tauri::LogicalSize::new(size.0, size.1),
    )?;
    set_webview_muted(&webview, muted);
    attach_native_events(app, &webview, slot);
    let _ = webview.navigate(game_url());
    debug_log(app, &format!("quadro aberto: C{slot}"));
    Ok(())
}

/// Fecha o quadro e espera ele sumir (para poder reabrir com o mesmo rótulo).
pub fn close_and_wait(app: &AppHandle, slot: u8) {
    let label = label_for(slot);
    if let Some(wv) = app.get_webview(&label) {
        let _ = wv.close();
    }
    for _ in 0..40 {
        if app.get_webview(&label).is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Recarrega o jogo. Depois de um erro, recria o quadro (a página pode ter caído).
pub fn reload_account(app: &AppHandle, slot: u8) {
    let failed = {
        let st = app.state::<Shared>();
        let st = st.0.lock().unwrap();
        st.runtime.get(&slot).map(|r| r.phase == Phase::Failed).unwrap_or(false)
    };
    match app.get_webview(&label_for(slot)) {
        Some(wv) if !failed => {
            let _ = wv.navigate(game_url());
        }
        _ => {
            close_and_wait(app, slot);
            if let Err(e) = open_account(app, slot) {
                debug_log(app, &format!("falha ao reabrir C{slot}: {e}"));
            }
        }
    }
    debug_log(app, &format!("recarregando: C{slot}"));
    apply_layout(app);
}

/// "Sair da conta": apaga os dados do perfil desta vaga (cookies, armazenamento, cache) e abre
/// o jogo de novo, numa página nova (o armazenamento de sessão da página antiga some junto).
pub fn logout_account(app: &AppHandle, slot: u8) -> Result<(), String> {
    if app.get_webview(&label_for(slot)).is_none() {
        open_account(app, slot).map_err(|e| e.to_string())?;
    }
    let wv = app.get_webview(&label_for(slot)).ok_or("Quadro da conta não encontrado.")?;
    let cleared = clear_profile_data(&wv);
    debug_log(app, &format!("sair da conta C{slot}: dados apagados={cleared}"));
    close_and_wait(app, slot);
    open_account(app, slot).map_err(|e| e.to_string())?;
    apply_layout(app);
    if cleared {
        Ok(())
    } else {
        Err("Não foi possível apagar o login desta vaga. Tente de novo.".into())
    }
}

/// Apaga os dados do perfil WebView2 do quadro e espera terminar.
fn clear_profile_data(webview: &tauri::Webview) -> bool {
    #[cfg(windows)]
    {
        let (tx, rx) = std::sync::mpsc::channel::<bool>();
        let _ = webview.with_webview(move |pw| unsafe {
            use webview2_com::ClearBrowsingDataCompletedHandler;
            use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2Profile2, ICoreWebView2_13};
            use windows_core::Interface;
            let done = tx.clone();
            let started = (|| -> windows_core::Result<()> {
                let core = pw.controller().CoreWebView2()?;
                let profile = core.cast::<ICoreWebView2_13>()?.Profile()?.cast::<ICoreWebView2Profile2>()?;
                profile.ClearBrowsingDataAll(&ClearBrowsingDataCompletedHandler::create(Box::new(move |result| {
                    let _ = done.send(result.is_ok());
                    Ok(())
                })))
            })();
            if started.is_err() {
                let _ = tx.send(false);
            }
        });
        rx.recv_timeout(Duration::from_secs(15)).unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        webview.clear_all_browsing_data().is_ok()
    }
}

/// Apaga a pasta do perfil de uma conta removida. O navegador demora um pouco a soltar o
/// perfil depois que o quadro fecha; se não der, fica anotado para a próxima abertura.
pub fn remove_profile_with_retry(app: &AppHandle, profile: String, attempts: u32) {
    let Some(id) = profile_bytes(&profile) else { return };
    for attempt in 1..=attempts {
        std::thread::sleep(Duration::from_millis(1500));
        match tauri::async_runtime::block_on(app.remove_profile(id)) {
            Ok(()) => {
                debug_log(app, &format!("perfil apagado ({attempt}ª tentativa)"));
                forget_pending_removal(app, &profile);
                return;
            }
            Err(e) => debug_log(app, &format!("perfil ainda em uso ({attempt}ª tentativa): {e}")),
        }
    }
    let st = app.state::<Shared>();
    let mut st = st.0.lock().unwrap();
    if !st.settings.pending_profile_removals.contains(&profile) {
        st.settings.pending_profile_removals.push(profile);
        st.save_settings();
    }
}

fn forget_pending_removal(app: &AppHandle, profile: &str) {
    let st = app.state::<Shared>();
    let mut st = st.0.lock().unwrap();
    let before = st.settings.pending_profile_removals.len();
    st.settings.pending_profile_removals.retain(|p| p != profile);
    if st.settings.pending_profile_removals.len() != before {
        st.save_settings();
    }
}

/// Volta para a grade 2×2.
pub fn show_grid(app: &AppHandle) {
    {
        let st = app.state::<Shared>();
        let mut st = st.0.lock().unwrap();
        st.settings.layout = Layout::Grade;
        st.save_settings();
    }
    apply_layout(app);
}

/// Põe uma conta em destaque (modo "Uma conta") e passa o teclado para o jogo dela.
pub fn focus_account(app: &AppHandle, slot: u8) -> Result<(), String> {
    {
        let st = app.state::<Shared>();
        let mut st = st.0.lock().unwrap();
        if st.account(slot).is_none() {
            return Err("Não há conta nessa vaga.".into());
        }
        st.settings.layout = Layout::Foco;
        st.settings.focused = Some(slot);
        st.save_settings();
    }
    apply_layout(app);
    if let Some(wv) = app.get_webview(&label_for(slot)) {
        let _ = wv.set_focus();
    }
    Ok(())
}

// ------------------------------------------------------------------ eventos nativos

/// Também chamada nos redirecionamentos (mesmo id): o domínio final é o que vale.
fn navigation_started(app: &AppHandle, slot: u8, id: u64, uri: &str) {
    let on_game_site = Url::parse(uri).map(|u| is_game_url(&u)).unwrap_or(false);
    {
        let st = app.state::<Shared>();
        let mut st = st.0.lock().unwrap();
        let rt = st.runtime.entry(slot).or_default();
        rt.phase = Phase::Loading;
        rt.load_started = Some(Instant::now());
        rt.nav_id = Some(id);
        rt.on_game_site = on_game_site;
    }
    later(app, apply_layout);
}

fn navigation_completed(app: &AppHandle, slot: u8, id: u64, success: bool, canceled: bool, code: i32) {
    let phase = {
        let st = app.state::<Shared>();
        let mut st = st.0.lock().unwrap();
        let rt = st.runtime.entry(slot).or_default();
        if rt.nav_id != Some(id) {
            return; // conclusão de uma navegação substituída por outra
        }
        rt.nav_id = None;
        rt.phase = if success {
            rt.loaded_at = Some(Instant::now());
            Phase::Loaded
        } else if canceled && rt.loaded_at.is_some() {
            Phase::Loaded // cancelada (ex.: download): a página anterior continua lá
        } else {
            Phase::Failed
        };
        rt.phase
    };
    if phase == Phase::Failed {
        debug_log(app, &format!("C{slot}: a página não carregou (erro {code})"));
    } else {
        debug_log(app, &format!("C{slot}: página carregada"));
    }
    later(app, apply_layout);
}

fn process_failed(app: &AppHandle, slot: u8, kind: i32) {
    {
        let st = app.state::<Shared>();
        let mut st = st.0.lock().unwrap();
        let rt = st.runtime.entry(slot).or_default();
        rt.phase = Phase::Failed;
        rt.nav_id = None;
    }
    debug_log(app, &format!("C{slot}: processo da página caiu (tipo {kind})"));
    later(app, apply_layout);
}

fn on_title(app: &AppHandle, slot: u8, title: String) {
    {
        let st = app.state::<Shared>();
        let mut st = st.0.lock().unwrap();
        let rt = st.runtime.entry(slot).or_default();
        if rt.title == title {
            return;
        }
        rt.title = title.chars().take(200).collect();
    }
    debug_log(app, &format!("C{slot}: título mudou"));
    later(app, emit_state);
}

/// Liga os eventos nativos do WebView2 deste quadro: navegação (Carregando/Erro), queda do
/// processo da página (Erro) e os atalhos Ctrl+1…4 do Hub. Nada disso roda dentro da página.
fn attach_native_events(app: &AppHandle, webview: &tauri::Webview, slot: u8) {
    #[cfg(windows)]
    {
        let app = app.clone();
        let _ = webview.with_webview(move |pw| unsafe {
            use webview2_com::Microsoft::Web::WebView2::Win32::*;
            use webview2_com::{
                AcceleratorKeyPressedEventHandler, NavigationCompletedEventHandler, NavigationStartingEventHandler,
                ProcessFailedEventHandler,
            };
            use windows_core::BOOL;

            let controller = pw.controller();
            let Ok(core) = controller.CoreWebView2() else { return };
            let mut token = 0i64;

            // O tratamento de navegação do Tauri (política de links) roda antes deste, porque
            // foi registrado na criação: aqui uma navegação bloqueada já chega cancelada.
            let a = app.clone();
            let _ = core.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut cancel = BOOL::default();
                    args.Cancel(&mut cancel)?;
                    if cancel.as_bool() {
                        return Ok(());
                    }
                    let mut id = 0u64;
                    args.NavigationId(&mut id)?;
                    let mut uri = windows_core::PWSTR::null();
                    args.Uri(&mut uri)?;
                    navigation_started(&a, slot, id, &webview2_com::take_pwstr(uri));
                    Ok(())
                })),
                &mut token,
            );

            let a = app.clone();
            let _ = core.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut ok = BOOL::default();
                    args.IsSuccess(&mut ok)?;
                    let mut status = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                    args.WebErrorStatus(&mut status)?;
                    let mut id = 0u64;
                    args.NavigationId(&mut id)?;
                    let canceled = status == COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED;
                    navigation_completed(&a, slot, id, ok.as_bool(), canceled, status.0);
                    Ok(())
                })),
                &mut token,
            );

            let a = app.clone();
            let _ = core.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                    args.ProcessFailedKind(&mut kind)?;
                    let page_down = kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
                        || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                        || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE;
                    if page_down {
                        process_failed(&a, slot, kind.0);
                    }
                    Ok(())
                })),
                &mut token,
            );

            // Ctrl+1…4 com o teclado dentro do jogo: troca a conta em destaque. Só esses quatro
            // atalhos são tratados pelo Hub; todo o resto do teclado vai para o jogo.
            let a = app.clone();
            let _ = controller.add_AcceleratorKeyPressed(
                &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
                    let Some(args) = args else { return Ok(()) };
                    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                    args.KeyEventKind(&mut kind)?;
                    if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN {
                        return Ok(());
                    }
                    let mut vk = 0u32;
                    args.VirtualKey(&mut vk)?;
                    if !(0x30..=0x34).contains(&vk) {
                        return Ok(());
                    }
                    let down = |k: u16| GetKeyState(k as i32) < 0;
                    if !down(VK_CONTROL.0) || down(VK_MENU.0) || down(VK_SHIFT.0) {
                        return Ok(());
                    }
                    let target = (vk - 0x30) as u8;
                    if target > MAX_ACCOUNTS {
                        return Ok(());
                    }
                    args.SetHandled(true)?;
                    // Ctrl+0 volta para a grade; Ctrl+1…4 põe a conta em destaque.
                    later(&a, move |app| {
                        if target == 0 {
                            show_grid(app);
                        } else {
                            let _ = focus_account(app, target);
                        }
                    });
                    Ok(())
                })),
                &mut token,
            );
        });
    }
    #[cfg(not(windows))]
    {
        let _ = (app, webview, slot);
    }
}

/// Mudo pelo próprio WebView2: a página continua tocando normalmente, só o som não sai.
pub fn set_webview_muted(webview: &tauri::Webview, muted: bool) {
    #[cfg(windows)]
    {
        let _ = webview.with_webview(move |pw| unsafe {
            use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
            use windows_core::Interface;
            if let Ok(core) = pw.controller().CoreWebView2() {
                if let Ok(core8) = core.cast::<ICoreWebView2_8>() {
                    let _ = core8.SetIsMuted(muted);
                }
            }
        });
    }
    #[cfg(not(windows))]
    {
        let _ = (webview, muted);
    }
}

pub fn set_muted(app: &AppHandle, slot: u8, muted: bool) {
    if let Some(wv) = app.get_webview(&label_for(slot)) {
        set_webview_muted(&wv, muted);
    }
}

// ------------------------------------------------------------------ layout e estado

/// Serializa os reposicionamentos pedidos por várias threads. Nunca roda na thread principal.
static LAYOUT: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Reposiciona a interface e os quadros conforme o tamanho da janela, o modo (grade/foco), o
/// estado de cada página e os diálogos abertos.
pub fn apply_layout(app: &AppHandle) {
    let _guard = LAYOUT.lock().unwrap_or_else(|e| e.into_inner());
    let Some(window) = app.get_window("main") else { return };
    if window.is_minimized().unwrap_or(false) {
        // Minimizado ninguém vê os jogos: todas as contas ficam ocultas e param de desenhar, mas
        // continuam conectadas (a caçada segue no servidor). O WebView2 não faz isso sozinho; a
        // documentação dele pede ao app que oculte as webviews ao minimizar.
        let slots = {
            let st = app.state::<Shared>();
            let st = st.0.lock().unwrap();
            st.slots()
        };
        for slot in slots {
            if let Some(wv) = app.get_webview(&label_for(slot)) {
                set_shown(app, slot, &wv, false);
            }
        }
        return;
    }
    let (Ok(size), Ok(scale)) = (window.inner_size(), window.scale_factor()) else { return };
    let win_w = size.width as f64 / scale;
    let win_h = size.height as f64 / scale;
    if win_w < 200.0 || win_h < 150.0 {
        return;
    }
    if let Some(ui) = app.get_webview("ui") {
        let _ = ui.set_bounds(to_bounds(Rect { x: 0.0, y: 0.0, w: win_w, h: win_h }));
    }

    let plan: Vec<(u8, Rect, f64, bool)> = {
        let st = app.state::<Shared>();
        let mut st = st.0.lock().unwrap();
        let stage = layout::stage(win_w, win_h);
        let slots = st.slots();
        let mut frames: HashMap<u8, Rect> = HashMap::new();
        let mut cells = Vec::new();
        let mut strip = None;
        let focused = st.focused_slot();
        match (st.settings.layout, focused) {
            (Layout::Foco, Some(f)) => {
                let others = slots.len() > 1;
                let main = layout::focus_main(stage, others);
                cells.push((f, main));
                frames.insert(f, main);
                if others {
                    strip = Some(layout::strip(stage));
                }
            }
            _ => {
                for slot in 1..=MAX_ACCOUNTS {
                    let cell = layout::grid_cell(stage, slot);
                    cells.push((slot, cell));
                    if slots.contains(&slot) {
                        frames.insert(slot, cell);
                    }
                }
            }
        }
        // Quem fica fora da tela no modo foco usa o tamanho do quadro em destaque, para o
        // jogo não se redesenhar ao trocar de conta.
        let main_size = focused
            .and_then(|f| frames.get(&f))
            .map(|fr| layout::game_rect(*fr))
            .map(|g| (g.w, g.h));
        let mut plan = Vec::new();
        for slot in slots {
            let shows_game = st.runtime.get(&slot).map(|r| r.shows_game()).unwrap_or(false);
            let target = match frames.get(&slot) {
                Some(frame) => {
                    let g = layout::game_rect(*frame);
                    st.game_sizes.insert(slot, (g.w, g.h));
                    if shows_game && !st.overlay {
                        g
                    } else {
                        layout::offscreen(g.w, g.h)
                    }
                }
                None => {
                    let (w, h) = main_size.or_else(|| st.game_sizes.get(&slot).copied()).unwrap_or(DEFAULT_GAME_SIZE);
                    layout::offscreen(w, h)
                }
            };
            // O zoom acompanha o tamanho do quadro (o mesmo dentro ou fora da tela).
            let zoom = zoom_for(st.settings.game_scale, target.w, target.h);
            st.zooms.insert(slot, zoom);
            // Contas sem moldura (as de fundo no modo "Uma conta") ficam ocultas de verdade: o
            // jogo para de desenhar, mas a página continua conectada. As que estão fora da tela
            // só por um instante (carregando, diálogo aberto) continuam visíveis.
            let visible = frames.contains_key(&slot);
            plan.push((slot, target, zoom, visible));
        }
        st.stage = stage;
        st.frames = frames;
        st.cells = cells;
        st.strip = strip;
        plan
    };

    for (slot, rect, zoom, visible) in plan {
        if let Some(wv) = app.get_webview(&label_for(slot)) {
            let _ = wv.set_bounds(to_bounds(rect));
            // Zoom nativo do WebView2 (SetZoomFactor), aplicado de fora da página. Reaplicado a
            // cada layout, porque um quadro recriado (sair da conta, erro) volta a 100%.
            let _ = wv.set_zoom(zoom);
            // IsVisible do WebView2: oculta, a página recebe `visibilitychange` e para de desenhar.
            set_shown(app, slot, &wv, visible);
        }
    }
    emit_state(app);
}

fn to_bounds(r: Rect) -> tauri::Rect {
    tauri::Rect {
        position: tauri::Position::Logical(tauri::LogicalPosition::new(r.x, r.y)),
        size: tauri::Size::Logical(tauri::LogicalSize::new(r.w, r.h)),
    }
}

/// Envia o estado atual só para a interface (as páginas do jogo não recebem nada).
pub fn emit_state(app: &AppHandle) {
    let snapshot = {
        let st = app.state::<Shared>();
        let st = st.0.lock().unwrap();
        st.snapshot()
    };
    let _ = app.emit_to(EventTarget::webview("ui"), "state", snapshot);
}

/// Abre os quadros de todas as contas salvas e tenta apagar perfis pendentes de remoção.
pub fn start_all(app: &AppHandle) {
    let (slots, pending) = {
        let st = app.state::<Shared>();
        let st = st.0.lock().unwrap();
        (st.slots(), st.settings.pending_profile_removals.clone())
    };
    for slot in slots {
        if let Err(e) = open_account(app, slot) {
            debug_log(app, &format!("falha ao abrir C{slot}: {e}"));
        }
    }
    apply_layout(app);
    for profile in pending {
        remove_profile_with_retry(app, profile, 1);
    }
}


/// Fecha o Hub em ordem: some com a janela na hora, fecha os quadros e a interface e espera o
/// navegador do WebView2 terminar antes de encerrar o processo. Sem isso, o navegador podia
/// continuar vivo por um tempo depois do Hub, e um Hub aberto logo em seguida (mesma pasta de
/// dados) colidia com ele e abria em branco.
pub fn shutdown(app: &AppHandle) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    debug_log(app, "janela principal fechada: encerrando");
    if let Some(window) = app.get_window("main") {
        let _ = window.hide();
    }
    let browser = crate::usage::browser_pid(app);
    let slots = {
        let st = app.state::<Shared>();
        let st = st.0.lock().unwrap();
        st.slots()
    };
    for slot in slots {
        close_and_wait(app, slot);
    }
    if let Some(ui) = app.get_webview("ui") {
        let _ = ui.close();
    }
    if let Some(pid) = browser {
        let started = Instant::now();
        let exited = crate::usage::wait_exit(pid, Duration::from_secs(10));
        debug_log(app, &format!("navegador {}: {:.1}s", if exited { "encerrado" } else { "ainda vivo, saindo mesmo assim" }, started.elapsed().as_secs_f64()));
    }
    app.exit(0);
}
#[cfg(test)]
mod tests {
    use super::*;

    fn frame(u: &str) -> bool {
        allowed_in_frame(&Url::parse(u).unwrap())
    }

    #[test]
    fn jogo_e_login_abrem_no_quadro() {
        assert!(frame("https://pokeafk.io/"));
        assert!(frame("https://pokeafk.io/api/auth/google/start"));
        assert!(frame("https://cn.pokeafk.io/"));
        assert!(frame("https://accounts.google.com/signin/oauth/v3/consent?x=1"));
        assert!(frame("https://discord.com/oauth2/authorize?x=1"));
        assert!(frame("about:blank"));
    }

    #[test]
    fn login_do_google_passa_pelo_dominio_do_pais() {
        // Depois da verificação em duas etapas, o Google grava o cookie nesses domínios.
        assert!(frame("https://accounts.google.com.br/accounts/SetSID?continue=x"));
        assert!(frame("https://accounts.youtube.com/accounts/SetSID?continue=x"));
        assert!(frame("https://accounts.google.co.uk/accounts/SetSID"));
        assert!(frame("https://accounts.google.de/accounts/SetSID"));
        assert!(frame("https://gds.google.com/web/chip"));
    }

    #[test]
    fn o_resto_vai_para_o_navegador() {
        assert!(!frame("https://docs.google.com/document/d/x"));
        assert!(!frame("https://www.twitch.tv/x"));
        assert!(!frame("https://accounts.google.evil.com/"));
        assert!(!frame("https://accounts.google.com.br.evil.com/"));
        assert!(!frame("https://pokeafk.io.evil.com/"));
        assert!(!frame("http://pokeafk.io/"));
        assert!(!frame("file:///C:/Windows/"));
    }

    #[test]
    fn so_o_pokeafk_conta_como_jogo() {
        assert!(is_game_url(&Url::parse("https://pokeafk.io/").unwrap()));
        assert!(!is_game_url(&Url::parse("https://accounts.google.com/").unwrap()));
        assert!(!is_game_url(&Url::parse("about:blank").unwrap()));
    }
}

/// Mostra ou oculta o quadro do jogo (IsVisible do WebView2) só quando muda, e registra no log.
/// Oculta, a página recebe `visibilitychange` e o jogo para de desenhar; a conexão continua.
fn set_shown(app: &AppHandle, slot: u8, webview: &tauri::Webview, visible: bool) {
    let changed = {
        let st = app.state::<Shared>();
        let mut st = st.0.lock().unwrap();
        st.shown.insert(slot, visible) != Some(visible)
    };
    if changed {
        let result = if visible { webview.show() } else { webview.hide() };
        debug_log(
            app,
            &format!("C{slot}: {} ({})", if visible { "visível" } else { "oculta" }, if result.is_ok() { "ok" } else { "falhou" }),
        );
    }
}
