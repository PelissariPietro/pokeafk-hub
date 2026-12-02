//! Medição de memória e CPU do app: o próprio executável mais todos os processos do WebView2
//! (navegador, GPU, rede e uma página por conta).

use crate::state::Usage;
use std::collections::HashMap;
use std::time::Instant;
use tauri::{AppHandle, Manager};

/// Lista os PIDs dos processos do WebView2 usados pelo app (consultado na thread da interface).
pub fn webview_pids(app: &AppHandle) -> Vec<u32> {
    let mut pids = vec![std::process::id()];
    #[cfg(windows)]
    {
        if let Some(ui) = app.get_webview("ui") {
            let (tx, rx) = std::sync::mpsc::channel();
            let _ = ui.with_webview(move |pw| {
                let mut found = Vec::new();
                unsafe {
                    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment8;
                    use windows_core::Interface;
                    if let Ok(env8) = pw.environment().cast::<ICoreWebView2Environment8>() {
                        if let Ok(list) = env8.GetProcessInfos() {
                            let mut count = 0u32;
                            if list.Count(&mut count).is_ok() {
                                for i in 0..count {
                                    if let Ok(info) = list.GetValueAtIndex(i) {
                                        let mut pid = 0i32;
                                        if info.ProcessId(&mut pid).is_ok() && pid > 0 {
                                            found.push(pid as u32);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let _ = tx.send(found);
            });
            if let Ok(found) = rx.recv_timeout(std::time::Duration::from_secs(2)) {
                pids.extend(found);
            }
        }
    }
    #[cfg(not(windows))]
    let _ = app;
    pids.sort_unstable();
    pids.dedup();
    pids
}

#[derive(Default)]
pub struct Sampler {
    last_cpu: HashMap<u32, u64>,
    last_at: Option<Instant>,
}

impl Sampler {
    pub fn sample(&mut self, pids: &[u32]) -> Option<Usage> {
        #[cfg(windows)]
        {
            let now = Instant::now();
            let mut ram_bytes = 0u64;
            let mut cpu_delta_100ns = 0u64;
            let mut current = HashMap::new();
            for &pid in pids {
                if let Some((mem, cpu)) = unsafe { process_stats(pid) } {
                    ram_bytes += mem;
                    if let Some(prev) = self.last_cpu.get(&pid) {
                        cpu_delta_100ns += cpu.saturating_sub(*prev);
                    }
                    current.insert(pid, cpu);
                }
            }
            let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
            let cpu_percent = match self.last_at {
                Some(prev) => {
                    let elapsed = now.duration_since(prev).as_secs_f64();
                    if elapsed > 0.0 {
                        (cpu_delta_100ns as f64 / 1e7) / (elapsed * cpus) * 100.0
                    } else {
                        0.0
                    }
                }
                None => 0.0,
            };
            self.last_cpu = current;
            self.last_at = Some(now);
            Some(Usage { ram_mb: ram_bytes as f64 / (1024.0 * 1024.0), cpu_percent, processes: pids.len() as u32 })
        }
        #[cfg(not(windows))]
        {
            let _ = pids;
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
