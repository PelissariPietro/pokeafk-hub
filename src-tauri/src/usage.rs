//! Medição de memória e CPU do app: o próprio executável mais todos os processos do WebView2,
//! separados por parte (navegador, GPU, utilitários, a interface e as páginas de cada conta).
//!
//! Para saber de qual conta é cada processo de página, o WebView2 informa os quadros que cada
//! processo atende (`GetProcessExtendedInfos`); subindo até o quadro principal e comparando com
//! o quadro principal de cada webview (`ICoreWebView2_20::FrameId`), sabemos a vaga. Tudo isso é
//! consulta ao navegador, de fora das páginas.

use crate::accounts::label_for;
use crate::state::{GroupUsage, Usage, MAX_ACCOUNTS};
use std::collections::HashMap;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Group {
    /// O executável do Hub.
    App,
    /// Processo principal do navegador WebView2 (compartilhado por todas as contas).
    Browser,
    Gpu,
    /// Rede, áudio, armazenamento e outros serviços do navegador.
    Utility,
    /// A página da interface do Hub.
    Ui,
    /// Páginas (e iframes) do jogo de uma vaga.
    Slot(u8),
    /// Processos de página que não deu para ligar a uma vaga.
    Other,
}

impl Group {
    pub const ORDER: [Group; 10] = [
        Group::Slot(1),
        Group::Slot(2),
        Group::Slot(3),
        Group::Slot(4),
        Group::Gpu,
        Group::Browser,
        Group::Utility,
        Group::Ui,
        Group::App,
        Group::Other,
    ];

    pub fn key(self) -> String {
        match self {
            Group::App => "app".into(),
            Group::Browser => "navegador".into(),
            Group::Gpu => "gpu".into(),
            Group::Utility => "utilitarios".into(),
            Group::Ui => "interface".into(),
            Group::Slot(n) => format!("c{n}"),
            Group::Other => "outros".into(),
        }
    }

    pub fn label(self) -> String {
        match self {
            Group::App => "Hub (app)".into(),
            Group::Browser => "Navegador WebView2".into(),
            Group::Gpu => "GPU (desenho)".into(),
            Group::Utility => "Rede, áudio e serviços".into(),
            Group::Ui => "Interface do Hub".into(),
            Group::Slot(n) => format!("Jogo da C{n}"),
            Group::Other => "Páginas sem vaga".into(),
        }
    }
}

pub struct Proc {
    pub pid: u32,
    pub group: Group,
}

/// Lista os processos do app e a parte de cada um. Roda fora da thread principal: as consultas
/// ao WebView2 vão para a thread principal e a resposta volta por canal.
pub fn processes(app: &AppHandle) -> Vec<Proc> {
    let mut out = vec![Proc { pid: std::process::id(), group: Group::App }];
    #[cfg(windows)]
    {
        let mut owners: HashMap<u32, Group> = HashMap::new();
        if let Some(id) = main_frame_id(app, "ui") {
            owners.insert(id, Group::Ui);
        }
        for slot in 1..=MAX_ACCOUNTS {
            if let Some(id) = main_frame_id(app, &label_for(slot)) {
                owners.insert(id, Group::Slot(slot));
            }
        }
        match win::extended_infos(app) {
            Some(list) => {
                for (pid, kind, tops) in list {
                    out.push(Proc { pid, group: win::classify(kind, &tops, &owners) });
                }
            }
            None => {
                for (pid, kind) in win::basic_infos(app) {
                    out.push(Proc { pid, group: win::classify(kind, &[], &owners) });
                }
            }
        }
    }
    #[cfg(not(windows))]
    let _ = app;
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| seen.insert(p.pid));
    out
}

#[cfg(windows)]
fn main_frame_id(app: &AppHandle, label: &str) -> Option<u32> {
    let wv = app.get_webview(label)?;
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = wv.with_webview(move |pw| unsafe {
        use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_20;
        use windows_core::Interface;
        let id = (|| -> windows_core::Result<u32> {
            let core = pw.controller().CoreWebView2()?;
            let mut id = 0u32;
            core.cast::<ICoreWebView2_20>()?.FrameId(&mut id)?;
            Ok(id)
        })();
        let _ = tx.send(id.ok());
    });
    rx.recv_timeout(Duration::from_secs(1)).ok().flatten()
}

#[cfg(windows)]
mod win {
    use super::Group;
    use std::collections::HashMap;
    use std::time::Duration;
    use tauri::{AppHandle, Manager};
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use windows_core::{Interface, BOOL};

    pub type Kind = COREWEBVIEW2_PROCESS_KIND;

    pub fn classify(kind: Kind, tops: &[u32], owners: &HashMap<u32, Group>) -> Group {
        if kind == COREWEBVIEW2_PROCESS_KIND_BROWSER {
            Group::Browser
        } else if kind == COREWEBVIEW2_PROCESS_KIND_GPU {
            Group::Gpu
        } else if kind == COREWEBVIEW2_PROCESS_KIND_RENDERER {
            tops.iter().find_map(|t| owners.get(t).copied()).unwrap_or(Group::Other)
        } else {
            Group::Utility
        }
    }

    /// (pid, tipo, quadros principais atendidos) de cada processo do navegador.
    pub fn extended_infos(app: &AppHandle) -> Option<Vec<(u32, Kind, Vec<u32>)>> {
        let ui = app.get_webview("ui")?;
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = ui.with_webview(move |pw| unsafe {
            let done = tx.clone();
            let started = (|| -> windows_core::Result<()> {
                let env13 = pw.environment().cast::<ICoreWebView2Environment13>()?;
                env13.GetProcessExtendedInfos(&webview2_com::GetProcessExtendedInfosCompletedHandler::create(Box::new(
                    move |result, list| {
                        let parsed = result.ok().and(list).and_then(|l| parse(&l).ok());
                        let _ = done.send(parsed);
                        Ok(())
                    },
                )))
            })();
            if started.is_err() {
                let _ = tx.send(None);
            }
        });
        rx.recv_timeout(Duration::from_secs(2)).ok().flatten()
    }

    unsafe fn parse(list: &ICoreWebView2ProcessExtendedInfoCollection) -> windows_core::Result<Vec<(u32, Kind, Vec<u32>)>> {
        let mut out = Vec::new();
        let mut n = 0u32;
        list.Count(&mut n)?;
        for i in 0..n {
            let info = list.GetValueAtIndex(i)?;
            let pinfo = info.ProcessInfo()?;
            let mut pid = 0i32;
            pinfo.ProcessId(&mut pid)?;
            let mut kind = Kind::default();
            pinfo.Kind(&mut kind)?;
            let mut tops = Vec::new();
            if let Ok(frames) = info.AssociatedFrameInfos() {
                let it = frames.GetIterator()?;
                let mut has = BOOL::default();
                it.HasCurrent(&mut has)?;
                while has.as_bool() {
                    if let Some(top) = top_frame_id(&it.GetCurrent()?) {
                        tops.push(top);
                    }
                    it.MoveNext(&mut has)?;
                }
            }
            if pid > 0 {
                out.push((pid as u32, kind, tops));
            }
        }
        Ok(out)
    }

    /// Sobe pelos quadros-pai até o quadro principal da página e devolve o id dele.
    unsafe fn top_frame_id(frame: &ICoreWebView2FrameInfo) -> Option<u32> {
        let mut cur = frame.cast::<ICoreWebView2FrameInfo2>().ok()?;
        for _ in 0..32 {
            match cur.ParentFrameInfo().and_then(|p| p.cast::<ICoreWebView2FrameInfo2>()) {
                Ok(parent) => cur = parent,
                Err(_) => break,
            }
        }
        let mut id = 0u32;
        cur.FrameId(&mut id).ok()?;
        Some(id)
    }

    /// Plano B para runtimes antigos: só o pid e o tipo de cada processo.
    pub fn basic_infos(app: &AppHandle) -> Vec<(u32, Kind)> {
        let Some(ui) = app.get_webview("ui") else { return Vec::new() };
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = ui.with_webview(move |pw| unsafe {
            let mut found = Vec::new();
            if let Ok(env8) = pw.environment().cast::<ICoreWebView2Environment8>() {
                if let Ok(list) = env8.GetProcessInfos() {
                    let mut count = 0u32;
                    if list.Count(&mut count).is_ok() {
                        for i in 0..count {
                            if let Ok(info) = list.GetValueAtIndex(i) {
                                let mut pid = 0i32;
                                let mut kind = Kind::default();
                                if info.ProcessId(&mut pid).is_ok() && info.Kind(&mut kind).is_ok() && pid > 0 {
                                    found.push((pid as u32, kind));
                                }
                            }
                        }
                    }
                }
            }
            let _ = tx.send(found);
        });
        rx.recv_timeout(Duration::from_secs(2)).unwrap_or_default()
    }
}


/// PID do processo principal do navegador WebView2 do app (o que precisa terminar antes de
/// outro Hub abrir a mesma pasta de dados).
pub fn browser_pid(app: &AppHandle) -> Option<u32> {
    #[cfg(windows)]
    {
        use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_PROCESS_KIND_BROWSER;
        win::basic_infos(app).into_iter().find(|(_, kind)| *kind == COREWEBVIEW2_PROCESS_KIND_BROWSER).map(|(pid, _)| pid)
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        None
    }
}

/// Espera um processo terminar. `true` se ele saiu (ou já não existia) dentro do prazo.
pub fn wait_exit(pid: u32, timeout: Duration) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
        use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
        let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return true };
        let done = WaitForSingleObject(handle, timeout.as_millis().min(u32::MAX as u128) as u32) == WAIT_OBJECT_0;
        let _ = CloseHandle(handle);
        done
    }
    #[cfg(not(windows))]
    {
        let _ = (pid, timeout);
        true
    }
}
/// Uso da placa de vídeo pelos contadores de desempenho do Windows ("GPU Engine" e "GPU Process
/// Memory"), os mesmos da coluna GPU do Gerenciador de Tarefas.
#[cfg(windows)]
mod gpu {
    use std::collections::HashMap;
    use windows::Win32::System::Performance::*;
    use windows_core::w;

    pub struct Counters {
        query: PDH_HQUERY,
        engine: PDH_HCOUNTER,
        memory: Option<PDH_HCOUNTER>,
    }

    // Os identificadores do PDH só são usados pela thread do monitor.
    unsafe impl Send for Counters {}

    /// Uso de um processo: (motor da GPU, %) para cada motor, e memória de vídeo dedicada (bytes).
    #[derive(Default)]
    pub struct ProcGpu {
        pub engines: Vec<(String, f64)>,
        pub dedicated: f64,
    }

    impl Counters {
        pub fn open() -> Option<Self> {
            unsafe {
                let mut query = PDH_HQUERY::default();
                if PdhOpenQueryW(None, 0, &mut query) != 0 {
                    return None;
                }
                let mut engine = PDH_HCOUNTER::default();
                if PdhAddEnglishCounterW(query, w!("\\GPU Engine(*)\\Utilization Percentage"), 0, &mut engine) != 0 {
                    PdhCloseQuery(query);
                    return None;
                }
                let mut memory = PDH_HCOUNTER::default();
                let memory = (PdhAddEnglishCounterW(query, w!("\\GPU Process Memory(*)\\Dedicated Usage"), 0, &mut memory) == 0).then_some(memory);
                // O uso é uma taxa: a primeira coleta só serve de base para a próxima.
                let _ = PdhCollectQueryData(query);
                Some(Self { query, engine, memory })
            }
        }

        pub fn sample(&mut self) -> Option<HashMap<u32, ProcGpu>> {
            unsafe {
                if PdhCollectQueryData(self.query) != 0 {
                    return None;
                }
                let mut out: HashMap<u32, ProcGpu> = HashMap::new();
                // Instância: "pid_1234_luid_0x0_0xD1C5_phys_0_eng_0_engtype_3D".
                for (name, value) in read(self.engine) {
                    if let Some((pid, engine)) = split_instance(&name) {
                        out.entry(pid).or_default().engines.push((engine.to_string(), value));
                    }
                }
                if let Some(memory) = self.memory {
                    for (name, value) in read(memory) {
                        if let Some((pid, _)) = split_instance(&name) {
                            out.entry(pid).or_default().dedicated += value;
                        }
                    }
                }
                Some(out)
            }
        }
    }

    impl Drop for Counters {
        fn drop(&mut self) {
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }

    /// "pid_1234_luid_…" → (1234, "luid_…").
    pub fn split_instance(name: &str) -> Option<(u32, &str)> {
        let rest = name.strip_prefix("pid_")?;
        let (pid, engine) = rest.split_once('_')?;
        Some((pid.parse().ok()?, engine))
    }

    unsafe fn read(counter: PDH_HCOUNTER) -> Vec<(String, f64)> {
        let mut size = 0u32;
        let mut count = 0u32;
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None) != PDH_MORE_DATA || size == 0 {
            return Vec::new();
        }
        // Os itens têm f64: o buffer precisa de alinhamento de 8 bytes.
        let mut buf = vec![0u64; (size as usize).div_ceil(8)];
        let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) != 0 {
            return Vec::new();
        }
        std::slice::from_raw_parts(items, count as usize)
            .iter()
            .filter(|i| i.FmtValue.CStatus == PDH_CSTATUS_VALID_DATA || i.FmtValue.CStatus == PDH_CSTATUS_NEW_DATA)
            .filter_map(|i| Some((i.szName.to_string().ok()?, i.FmtValue.Anonymous.doubleValue)))
            .collect()
    }
}

/// Uso da GPU de um conjunto de processos, como o Gerenciador de Tarefas: soma os processos em
/// cada motor e fica com o motor mais usado.
#[cfg(windows)]
fn gpu_percent<'a>(per_pid: impl Iterator<Item = &'a gpu::ProcGpu>) -> f64 {
    let mut engines: HashMap<&str, f64> = HashMap::new();
    for p in per_pid {
        for (engine, v) in &p.engines {
            *engines.entry(engine.as_str()).or_insert(0.0) += v;
        }
    }
    engines.values().copied().fold(0.0, f64::max).min(100.0)
}

#[derive(Default)]
pub struct Sampler {
    last_cpu: HashMap<u32, u64>,
    last_at: Option<Instant>,
    #[cfg(windows)]
    gpu: Option<gpu::Counters>,
    #[cfg(windows)]
    gpu_tried: bool,
}

impl Sampler {
    pub fn sample(&mut self, procs: &[Proc]) -> Option<Usage> {
        #[cfg(windows)]
        {
            let now = Instant::now();
            let elapsed = self.last_at.map(|t| now.duration_since(t).as_secs_f64()).unwrap_or(0.0);
            let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
            let pct = |delta_100ns: u64| {
                if elapsed > 0.0 {
                    (delta_100ns as f64 / 1e7) / (elapsed * cpus) * 100.0
                } else {
                    0.0
                }
            };
            if !self.gpu_tried {
                self.gpu_tried = true;
                self.gpu = gpu::Counters::open();
            }
            let gpu_by_pid = self.gpu.as_mut().and_then(|g| g.sample());

            let mut groups: HashMap<Group, (u64, u64, u32)> = HashMap::new();
            let mut pids_by_group: HashMap<Group, Vec<u32>> = HashMap::new();
            let mut current = HashMap::new();
            for p in procs {
                if let Some((mem, cpu)) = unsafe { process_stats(p.pid) } {
                    let delta = self.last_cpu.get(&p.pid).map(|prev| cpu.saturating_sub(*prev)).unwrap_or(0);
                    current.insert(p.pid, cpu);
                    let g = groups.entry(p.group).or_insert((0, 0, 0));
                    g.0 += mem;
                    g.1 += delta;
                    g.2 += 1;
                    pids_by_group.entry(p.group).or_default().push(p.pid);
                }
            }
            self.last_cpu = current;
            self.last_at = Some(now);
            let mb = |b: u64| b as f64 / (1024.0 * 1024.0);
            // GPU (%) e memória de vídeo dedicada (MB) de um conjunto de pids; None sem contadores.
            let gpu_of = |pids: &[u32]| -> (Option<f64>, Option<f64>) {
                match &gpu_by_pid {
                    Some(map) => {
                        let used: Vec<&gpu::ProcGpu> = pids.iter().filter_map(|p| map.get(p)).collect();
                        let vram: f64 = used.iter().map(|g| g.dedicated).sum();
                        (Some(gpu_percent(used.into_iter())), Some(vram / (1024.0 * 1024.0)))
                    }
                    None => (None, None),
                }
            };
            let total_mem: u64 = groups.values().map(|g| g.0).sum();
            let total_cpu: u64 = groups.values().map(|g| g.1).sum();
            let total_procs: u32 = groups.values().map(|g| g.2).sum();
            let all_pids: Vec<u32> = pids_by_group.values().flatten().copied().collect();
            let (gpu_total, vram_total) = gpu_of(&all_pids);
            let list = Group::ORDER
                .iter()
                .filter_map(|g| {
                    groups.get(g).map(|(m, c, n)| {
                        let (gpu, vram) = gpu_of(pids_by_group.get(g).map(Vec::as_slice).unwrap_or(&[]));
                        GroupUsage {
                            key: g.key(),
                            label: g.label(),
                            ram_mb: mb(*m),
                            cpu_percent: pct(*c),
                            gpu_percent: gpu,
                            vram_mb: vram,
                            processes: *n,
                        }
                    })
                })
                .collect();
            Some(Usage {
                ram_mb: mb(total_mem),
                cpu_percent: pct(total_cpu),
                gpu_percent: gpu_total,
                vram_mb: vram_total,
                processes: total_procs,
                groups: list,
            })
        }
        #[cfg(not(windows))]
        {
            let _ = procs;
            None
        }
    }
}

/// (memória em bytes, tempo total de CPU em unidades de 100 ns)
///
/// A memória é o "conjunto de trabalho privado", a mesma coluna "Memória" do Gerenciador de
/// Tarefas. Em versões do Windows sem essa contagem, cai para a memória privada confirmada.
#[cfg(windows)]
unsafe fn process_stats(pid: u32) -> Option<(u64, u64)> {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX, PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;

    let mut ex2 = PROCESS_MEMORY_COUNTERS_EX2 {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        ..Default::default()
    };
    let mem = if K32GetProcessMemoryInfo(handle, &mut ex2 as *mut PROCESS_MEMORY_COUNTERS_EX2 as *mut PROCESS_MEMORY_COUNTERS, ex2.cb).as_bool() {
        Some(ex2.PrivateWorkingSetSize as u64)
    } else {
        let mut ex = PROCESS_MEMORY_COUNTERS_EX {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        K32GetProcessMemoryInfo(handle, &mut ex as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS, ex.cb)
            .as_bool()
            .then_some(ex.PrivateUsage as u64)
    };

    let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    let times_ok = GetProcessTimes(handle, &mut c, &mut e, &mut k, &mut u).is_ok();
    let _ = CloseHandle(handle);
    let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    let cpu = if times_ok { ft(k) + ft(u) } else { 0 };
    Some((mem?, cpu))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn instancia_da_gpu() {
        assert_eq!(
            gpu::split_instance("pid_1234_luid_0x00000000_0x0000D1C5_phys_0_eng_0_engtype_3D"),
            Some((1234, "luid_0x00000000_0x0000D1C5_phys_0_eng_0_engtype_3D"))
        );
        assert_eq!(gpu::split_instance("_Total"), None);
        assert_eq!(gpu::split_instance("pid_x_luid"), None);
    }

    #[test]
    fn gpu_soma_por_motor_e_fica_com_o_maior() {
        // Como o Gerenciador de Tarefas: 3D = 20 + 15 = 35, cópia = 5 + 10 = 15 → 35%.
        let a = gpu::ProcGpu { engines: vec![("eng_0_3D".into(), 20.0), ("eng_1_Copy".into(), 5.0)], dedicated: 0.0 };
        let b = gpu::ProcGpu { engines: vec![("eng_0_3D".into(), 15.0), ("eng_1_Copy".into(), 10.0)], dedicated: 0.0 };
        assert_eq!(gpu_percent([&a, &b].into_iter()), 35.0);
        assert_eq!(gpu_percent(std::iter::empty()), 0.0);
    }
}
