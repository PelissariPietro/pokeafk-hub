//! Estado do app: configurações salvas em disco e situação de cada conta em tempo de execução.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// O pokeAFK permite até 4 contas por IP. O Hub nunca passa disso (é regra do jogo).
pub const MAX_ACCOUNTS: u8 = 4;
/// Tamanho máximo do apelido de uma conta (só aparece no Hub).
pub const NICKNAME_MAX: usize = 24;
/// Depois que a página termina de carregar, espera um pouco antes de mostrar "Jogando": a página
/// inicial do site (sem login) troca o título logo depois de abrir.
pub const SETTLE: Duration = Duration::from_secs(2);
/// Uma página que não termina de carregar nesse tempo é mostrada como "Erro".
pub const LOAD_TIMEOUT: Duration = Duration::from_secs(90);

/// Escala "Auto": o jogo troca para o layout compacto abaixo de 1001 px de largura e de
/// 521 px de altura (media queries públicas do pokeafk.io). Com o zoom do WebView2 abaixo de
/// 100%, o jogo enxerga uma tela maior que o quadro e mantém o layout de computador.
pub const AUTO_VIEW_W: f64 = 1024.0;
pub const AUTO_VIEW_H: f64 = 540.0;
/// Menor zoom do modo Auto: abaixo disso o texto do jogo fica pequeno demais.
pub const AUTO_MIN_ZOOM: f64 = 0.5;
/// Escalas fixas oferecidas pela interface (0 = Auto).
pub const GAME_SCALES: [u16; 4] = [0, 100, 80, 67];

/// Zoom do quadro do jogo para a escala escolhida (0 = Auto) e o tamanho do quadro.
pub fn zoom_for(scale: u16, game_w: f64, game_h: f64) -> f64 {
    if scale == 0 {
        let z = (game_w / AUTO_VIEW_W).min(game_h / AUTO_VIEW_H).clamp(AUTO_MIN_ZOOM, 1.0);
        (z * 100.0).floor() / 100.0
    } else {
        f64::from(scale.clamp(50, 100)) / 100.0
    }
}

/// Aparência do Hub. Escuro é o padrão (o visual do site do pokeAFK); claro segue o HUD claro
/// do jogo.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Escuro,
    Claro,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    /// As contas lado a lado, cada vaga num canto fixo da grade 2×2.
    #[default]
    Grade,
    /// Uma conta em destaque; as outras continuam abertas, fora da tela.
    Foco,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AccountCfg {
    /// Vaga 1 a 4 (C1–C4).
    pub slot: u8,
    pub nickname: String,
    /// Perfil do WebView2 desta conta: 16 bytes em hexadecimal. Cookies, armazenamento e cache
    /// ficam separados por perfil.
    pub profile: String,
    #[serde(default = "default_true")]
    pub muted: bool,
    /// Ícone escolhido pelo usuário: nome do arquivo na pasta `icones` das configurações.
    /// Só aparece no Hub, nunca vai para o jogo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

fn default_true() -> bool {
    true
}

/// Tamanho máximo do ícone de uma conta.
pub const ICON_MAX_BYTES: usize = 2 * 1024 * 1024;

/// Formato da imagem pelos primeiros bytes (não confia na extensão nem no tipo informado):
/// devolve (extensão, tipo MIME).
pub fn icon_format(bytes: &[u8]) -> Option<(&'static str, &'static str)> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(("png", "image/png"))
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(("jpg", "image/jpeg"))
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some(("gif", "image/gif"))
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some(("webp", "image/webp"))
    } else {
        None
    }
}

/// Nome de ícone gravado pelo Hub: "<perfil>-<número>.<ext>". Qualquer outro nome (por
/// exemplo, um settings.json editado com "..\") é descartado.
pub fn valid_icon_name(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else { return false };
    matches!(ext, "png" | "jpg" | "gif" | "webp")
        && !stem.is_empty()
        && stem.len() <= 64
        && stem.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub accounts: Vec<AccountCfg>,
    pub layout: Layout,
    pub focused: Option<u8>,
    /// Escala do jogo nos quadros, em %: 0 = Auto (ajusta ao tamanho do quadro).
    pub game_scale: u16,
    /// Aparência do Hub (o jogo tem a dele, nas configurações do próprio jogo).
    pub theme: Theme,
    /// Perfis de contas removidas cuja pasta ainda não pôde ser apagada (o navegador ainda a
    /// usava). O app tenta de novo na próxima abertura.
    pub pending_profile_removals: Vec<String>,
}

/// Fase da navegação do quadro, vista pelos eventos nativos do WebView2.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Phase {
    #[default]
    Loading,
    Loaded,
    Failed,
}

/// As quatro palavras de status do design: Jogando, Carregando…, Erro e Sem login.
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Playing,
    Loading,
    Error,
    NoLogin,
}

#[derive(Debug, Default, Clone)]
pub struct Runtime {
    pub phase: Phase,
    pub load_started: Option<Instant>,
    pub loaded_at: Option<Instant>,
    /// Navegação em andamento (id do WebView2). Conclusões de outras navegações são ignoradas.
    pub nav_id: Option<u64>,
    /// Título do documento, informado pelo WebView2 (sem script na página).
    pub title: String,
    /// A página atual é do pokeafk.io. Fora dele, o quadro está numa tela de login
    /// (Google ou Discord).
    pub on_game_site: bool,
}

impl Runtime {
    pub fn status(&self, now: Instant) -> Status {
        match self.phase {
            Phase::Failed => Status::Error,
            Phase::Loading => {
                let late = self.load_started.map(|t| now.duration_since(t) > LOAD_TIMEOUT).unwrap_or(false);
                if late {
                    Status::Error
                } else {
                    Status::Loading
                }
            }
            Phase::Loaded if !self.on_game_site => Status::NoLogin,
            Phase::Loaded => title_status(&self.title).unwrap_or_else(|| {
                let settled = self.loaded_at.map(|t| now.duration_since(t) >= SETTLE).unwrap_or(true);
                if settled {
                    Status::Playing
                } else {
                    Status::Loading
                }
            }),
        }
    }

    /// O jogo só aparece no quadro com a página carregada. Carregando ou com erro, o quadro
    /// mostra o aviso da interface (a página segue aberta, fora da tela).
    pub fn shows_game(&self) -> bool {
        self.phase == Phase::Loaded
    }
}

/// Status a partir do título da página do pokeAFK (comportamento público do site):
/// - "pokeAFK · MMO idle…": página inicial do site, mostrada a quem não está logado;
/// - "#12 · pokeAFK": fila de entrada do jogo;
/// - "pokeAFK": o jogo. Devolve `None` e quem chama decide entre Carregando e Jogando.
pub fn title_status(title: &str) -> Option<Status> {
    let t = title.trim();
    if t.starts_with('#') {
        return Some(Status::Loading);
    }
    if let Some(rest) = t.strip_prefix("pokeAFK") {
        if rest.trim_start().starts_with('·') {
            return Some(Status::NoLogin);
        }
    }
    None
}

#[derive(Serialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub ram_mb: f64,
    pub cpu_percent: f64,
    /// Uso da GPU como no Gerenciador de Tarefas (motor mais usado); None sem os contadores.
    pub gpu_percent: Option<f64>,
    /// Memória de vídeo dedicada.
    pub vram_mb: Option<f64>,
    pub processes: u32,
    /// Por parte: jogo de cada vaga, GPU, navegador, serviços, interface e o próprio Hub.
    pub groups: Vec<GroupUsage>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct GroupUsage {
    /// Chave fixa ("c1", "gpu", "navegador"…), usada nas colunas do log.
    pub key: String,
    pub label: String,
    pub ram_mb: f64,
    pub cpu_percent: f64,
    pub gpu_percent: Option<f64>,
    pub vram_mb: Option<f64>,
    pub processes: u32,
}

#[derive(Default)]
pub struct AppState {
    pub settings: Settings,
    pub settings_path: Option<PathBuf>,
    pub runtime: HashMap<u8, Runtime>,
    pub usage: Option<Usage>,
    pub stage: Rect,
    /// Moldura de cada conta visível (a interface desenha a barra e a borda nela).
    pub frames: HashMap<u8, Rect>,
    /// Células da grade (uma por vaga) ou, no modo foco, só a da conta em destaque.
    pub cells: Vec<(u8, Rect)>,
    /// Faixa "Rodando em segundo plano" do modo foco.
    pub strip: Option<Rect>,
    /// Um diálogo ou menu da interface está aberto: os quadros do jogo saem da tela por um
    /// instante (o jogo continua rodando) para não cobrir o diálogo.
    pub overlay: bool,
    /// Último tamanho visível do quadro de cada conta, usado enquanto ele fica fora da tela.
    pub game_sizes: HashMap<u8, (f64, f64)>,
    /// Zoom aplicado ao quadro de cada conta (1.0 = 100%).
    pub zooms: HashMap<u8, f64>,
    /// Visibilidade aplicada a cada quadro do jogo (IsVisible do WebView2). Oculta, a página
    /// para de desenhar mas continua conectada.
    pub shown: HashMap<u8, bool>,
}

#[derive(Default)]
pub struct Shared(pub Mutex<AppState>);

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    pub slot: u8,
    pub nickname: String,
    pub muted: bool,
    pub status: Status,
    pub frame: Option<Rect>,
    pub zoom: Option<f64>,
    /// Nome do arquivo do ícone (muda a cada troca): a interface busca a imagem quando muda.
    pub icon: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct CellView {
    pub slot: u8,
    pub rect: Rect,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub accounts: Vec<AccountView>,
    pub cells: Vec<CellView>,
    pub strip: Option<Rect>,
    pub layout: Layout,
    pub focused: Option<u8>,
    pub game_scale: u16,
    pub theme: Theme,
    pub overlay: bool,
    pub usage: Option<Usage>,
    pub stage: Rect,
    pub max_accounts: u8,
    pub free_slot: Option<u8>,
    pub version: &'static str,
}

impl AppState {
    pub fn account(&self, slot: u8) -> Option<&AccountCfg> {
        self.settings.accounts.iter().find(|a| a.slot == slot)
    }

    pub fn account_mut(&mut self, slot: u8) -> Option<&mut AccountCfg> {
        self.settings.accounts.iter_mut().find(|a| a.slot == slot)
    }

    /// Primeira vaga livre (C1 a C4), se houver.
    pub fn free_slot(&self) -> Option<u8> {
        (1..=MAX_ACCOUNTS).find(|s| self.account(*s).is_none())
    }

    pub fn slots(&self) -> Vec<u8> {
        let mut s: Vec<u8> = self.settings.accounts.iter().map(|a| a.slot).collect();
        s.sort_unstable();
        s
    }

    /// Conta em destaque no modo foco: a escolhida, se existir; senão a primeira.
    pub fn focused_slot(&self) -> Option<u8> {
        match self.settings.focused {
            Some(f) if self.account(f).is_some() => Some(f),
            _ => self.slots().first().copied(),
        }
    }

    pub fn status_of(&self, slot: u8, now: Instant) -> Status {
        self.runtime.get(&slot).map(|rt| rt.status(now)).unwrap_or(Status::Loading)
    }

    /// Pasta dos ícones das contas, ao lado do settings.json.
    pub fn icons_dir(&self) -> Option<PathBuf> {
        self.settings_path.as_ref().and_then(|p| p.parent()).map(|d| d.join("icones"))
    }

    pub fn load_settings(&mut self, path: PathBuf) {
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(s) = serde_json::from_str::<Settings>(&text) {
                self.settings = normalize(s);
            }
        }
        self.settings_path = Some(path);
    }

    /// Grava num arquivo temporário e troca, para nunca deixar um settings.json pela metade.
    pub fn save_settings(&self) {
        let Some(path) = &self.settings_path else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.settings) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, path);
            }
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let now = Instant::now();
        let accounts = self
            .slots()
            .into_iter()
            .filter_map(|slot| self.account(slot))
            .map(|a| AccountView {
                slot: a.slot,
                nickname: a.nickname.clone(),
                muted: a.muted,
                status: self.status_of(a.slot, now),
                frame: self.frames.get(&a.slot).copied(),
                zoom: self.zooms.get(&a.slot).copied(),
                icon: a.icon.clone(),
            })
            .collect();
        Snapshot {
            accounts,
            cells: self.cells.iter().map(|(slot, rect)| CellView { slot: *slot, rect: *rect }).collect(),
            strip: self.strip,
            layout: self.settings.layout,
            focused: self.focused_slot(),
            game_scale: self.settings.game_scale,
            theme: self.settings.theme,
            overlay: self.overlay,
            usage: self.usage.clone(),
            stage: self.stage,
            max_accounts: MAX_ACCOUNTS,
            free_slot: self.free_slot(),
            version: env!("CARGO_PKG_VERSION"),
        }
    }
}

/// Descarta entradas inválidas de um settings.json editado à mão ou de versão antiga.
pub fn normalize(mut s: Settings) -> Settings {
    let mut seen_slots = Vec::new();
    let mut seen_profiles = Vec::new();
    s.accounts.retain(|a| {
        let ok = (1..=MAX_ACCOUNTS).contains(&a.slot)
            && !seen_slots.contains(&a.slot)
            && profile_bytes(&a.profile).is_some()
            && !seen_profiles.contains(&a.profile);
        if ok {
            seen_slots.push(a.slot);
            seen_profiles.push(a.profile.clone());
        }
        ok
    });
    s.accounts.truncate(MAX_ACCOUNTS as usize);
    for a in &mut s.accounts {
        a.nickname = clean_nickname(&a.nickname, a.slot);
        a.icon = a.icon.take().filter(|n| valid_icon_name(n));
    }
    s.accounts.sort_by_key(|a| a.slot);
    s.pending_profile_removals.retain(|p| profile_bytes(p).is_some() && !seen_profiles.contains(p));
    if s.focused.map(|f| !seen_slots.contains(&f)).unwrap_or(false) {
        s.focused = None;
    }
    if !GAME_SCALES.contains(&s.game_scale) {
        s.game_scale = 0;
    }
    s
}

/// Apelido só para exibição: sem caracteres de controle, espaços simples, até 24 caracteres.
/// Vazio vira "Conta N".
pub fn clean_nickname(raw: &str, slot: u8) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let cut: String = cleaned.chars().take(NICKNAME_MAX).collect();
    let cut = cut.trim().to_string();
    if cut.is_empty() {
        format!("Conta {slot}")
    } else {
        cut
    }
}

/// Identificador novo de perfil: 16 bytes aleatórios em hexadecimal (32 caracteres).
pub fn new_profile_id(existing: &[String]) -> String {
    use std::hash::{BuildHasher, Hasher};
    loop {
        let mut bytes = [0u8; 16];
        for (i, chunk) in bytes.chunks_mut(8).enumerate() {
            // RandomState é semeado com dados aleatórios do sistema a cada instância.
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            h.write_u128(nanos);
            h.write_u32(std::process::id());
            h.write_usize(i);
            chunk.copy_from_slice(&h.finish().to_le_bytes());
        }
        let id = profile_hex(&bytes);
        if !existing.contains(&id) {
            return id;
        }
    }
}

pub fn profile_hex(bytes: &[u8; 16]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn profile_bytes(hex: &str) -> Option<[u8; 16]> {
    if hex.len() != 32 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titulo_da_pagina_inicial_e_sem_login() {
        assert_eq!(title_status("pokeAFK · MMO idle com gráficos de Game Boy Advance"), Some(Status::NoLogin));
        assert_eq!(title_status("pokeAFK · Idle MMO with Game Boy Advance graphics"), Some(Status::NoLogin));
    }

    #[test]
    fn titulo_da_fila_e_carregando() {
        assert_eq!(title_status("#12 · pokeAFK"), Some(Status::Loading));
    }

    #[test]
    fn titulo_do_jogo_depende_do_tempo() {
        assert_eq!(title_status("pokeAFK"), None);
        let now = Instant::now();
        let mut rt = Runtime { phase: Phase::Loaded, loaded_at: Some(now), title: "pokeAFK".into(), on_game_site: true, ..Default::default() };
        assert_eq!(rt.status(now), Status::Loading, "logo depois de carregar ainda pode virar a página inicial");
        rt.loaded_at = Some(now - SETTLE);
        assert_eq!(rt.status(now), Status::Playing);
    }

    #[test]
    fn tela_de_login_do_google_e_sem_login() {
        let now = Instant::now();
        let rt = Runtime {
            phase: Phase::Loaded,
            loaded_at: Some(now - SETTLE),
            title: "Fazer Login com o Google".into(),
            on_game_site: false,
            ..Default::default()
        };
        assert_eq!(rt.status(now), Status::NoLogin);
        assert!(rt.shows_game(), "a tela de login aparece no quadro");
    }

    #[test]
    fn carregamento_demorado_vira_erro() {
        let now = Instant::now();
        let rt = Runtime { phase: Phase::Loading, load_started: Some(now - LOAD_TIMEOUT - Duration::from_secs(1)), ..Default::default() };
        assert_eq!(rt.status(now), Status::Error);
        assert!(!rt.shows_game());
    }

    #[test]
    fn apelido_limpo() {
        assert_eq!(clean_nickname("  Ash   Principal \n", 1), "Ash Principal");
        assert_eq!(clean_nickname("", 3), "Conta 3");
        assert_eq!(clean_nickname("\u{7}\t", 2), "Conta 2");
        assert_eq!(clean_nickname(&"á".repeat(40), 1).chars().count(), NICKNAME_MAX);
    }

    #[test]
    fn perfil_ida_e_volta() {
        let id = new_profile_id(&[]);
        assert_eq!(id.len(), 32);
        let bytes = profile_bytes(&id).unwrap();
        assert_eq!(profile_hex(&bytes), id);
        assert!(profile_bytes("xyz").is_none());
        let other = new_profile_id(&[id.clone()]);
        assert_ne!(other, id);
    }

    #[test]
    fn configuracao_invalida_e_descartada() {
        let p1 = new_profile_id(&[]);
        let p2 = new_profile_id(&[p1.clone()]);
        let s = Settings {
            accounts: vec![
                AccountCfg { slot: 2, nickname: " B ".into(), profile: p1.clone(), muted: true, icon: None },
                AccountCfg { slot: 2, nickname: "duplicada".into(), profile: p2.clone(), muted: true, icon: None },
                AccountCfg { slot: 9, nickname: "vaga inexistente".into(), profile: p2.clone(), muted: true, icon: None },
                AccountCfg { slot: 1, nickname: "perfil repetido".into(), profile: p1.clone(), muted: true, icon: None },
                AccountCfg { slot: 1, nickname: "A".into(), profile: p2.clone(), muted: false, icon: None },
            ],
            layout: Layout::Foco,
            focused: Some(4),
            game_scale: 37,
            theme: Theme::Claro,
            pending_profile_removals: vec![p1.clone(), "invalido".into()],
        };
        let n = normalize(s);
        assert_eq!(n.accounts.iter().map(|a| a.slot).collect::<Vec<_>>(), vec![1, 2]);
        assert_eq!(n.accounts[1].nickname, "B");
        assert_eq!(n.focused, None);
        assert_eq!(n.game_scale, 0, "escala fora das opções volta para Auto");
        assert!(n.pending_profile_removals.is_empty(), "perfil em uso não pode ser apagado");
    }

    #[test]
    fn zoom_auto_mantem_o_layout_de_computador() {
        // Grade 2×2 numa tela 1920×1080: quadro do jogo com ~818×448 px.
        let z = zoom_for(0, 818.0, 448.0);
        assert!(818.0 / z >= 1001.0 && 448.0 / z >= 521.0, "o jogo precisa enxergar 1001×521 ou mais (zoom {z})");
        // Janela 1440×900: o quadro é pequeno, mas o zoom não desce de 50%.
        assert_eq!(zoom_for(0, 578.0, 378.0), 0.56);
        assert_eq!(zoom_for(0, 300.0, 200.0), AUTO_MIN_ZOOM);
        // Uma conta em destaque: quadro grande, zoom normal.
        assert_eq!(zoom_for(0, 1170.0, 756.0), 1.0);
    }

    #[test]
    fn icone_pelo_conteudo_e_nao_pelo_nome() {
        assert_eq!(icon_format(b"\x89PNG\r\n\x1a\n...").map(|f| f.0), Some("png"));
        assert_eq!(icon_format(&[0xFF, 0xD8, 0xFF, 0xE0]).map(|f| f.0), Some("jpg"));
        assert_eq!(icon_format(b"GIF89a....").map(|f| f.0), Some("gif"));
        assert_eq!(icon_format(b"RIFF\0\0\0\0WEBPVP8 ").map(|f| f.0), Some("webp"));
        assert_eq!(icon_format(b"<html><script>"), None);
        assert_eq!(icon_format(b"MZ\x90\0"), None, "executável não é imagem");
    }

    #[test]
    fn nome_de_icone_seguro() {
        assert!(valid_icon_name("2b4431012cb99a791bb22d69d3352084-1796240000000.png"));
        assert!(!valid_icon_name("..\\..\\settings.json"));
        assert!(!valid_icon_name("../x.png"));
        assert!(!valid_icon_name("abc.exe"));
        assert!(!valid_icon_name(".png"));
    }

    #[test]
    fn tema_padrao_e_escuro() {
        assert_eq!(Settings::default().theme, Theme::Escuro);
        // settings.json de versões antigas (sem o campo) abre no escuro.
        let antigo: Settings = serde_json::from_str(r#"{"layout":"grade"}"#).unwrap();
        assert_eq!(antigo.theme, Theme::Escuro);
        let claro: Settings = serde_json::from_str(r#"{"theme":"claro"}"#).unwrap();
        assert_eq!(claro.theme, Theme::Claro);
    }

    #[test]
    fn zoom_fixo_ignora_o_tamanho() {
        assert_eq!(zoom_for(100, 300.0, 200.0), 1.0);
        assert_eq!(zoom_for(80, 2000.0, 1000.0), 0.8);
        assert_eq!(zoom_for(67, 800.0, 450.0), 0.67);
    }
}
