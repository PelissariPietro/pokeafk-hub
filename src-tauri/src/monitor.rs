//! Tarefa em segundo plano: a cada segundo recalcula o status das contas (o "Jogando" depende
//! do tempo desde o carregamento e o "Erro" de carregamentos demorados); a cada 5 s mede o uso de
//! RAM, CPU e GPU do app por parte, para o modal Desempenho. Não interage com as páginas do jogo.

use crate::state::{Shared, Status};
use crate::{accounts, usage};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const USAGE_EVERY: Duration = Duration::from_secs(5);

pub fn start(app: AppHandle) {
    std::thread::spawn(move || {
        let mut sampler = usage::Sampler::default();
        let mut last_usage = Instant::now() - USAGE_EVERY;
        let mut last_status: Vec<(u8, Status)> = Vec::new();
        loop {
            std::thread::sleep(Duration::from_secs(1));
            if app.get_window("main").is_none() {
                continue;
            }
            let status: Vec<(u8, Status)> = {
                let st = app.state::<Shared>();
                let st = st.0.lock().unwrap();
                let now = Instant::now();
                st.slots().into_iter().map(|s| (s, st.status_of(s, now))).collect()
            };
            let mut emit = false;
            if status != last_status {
                let text: Vec<String> = status.iter().map(|(s, v)| format!("C{s}={v:?}")).collect();
                accounts::debug_log(&app, &format!("status: {}", text.join(", ")));
                last_status = status;
                emit = true;
            }
            if last_usage.elapsed() >= USAGE_EVERY {
                last_usage = Instant::now();
                let procs = usage::processes(&app);
                if let Some(u) = sampler.sample(&procs) {
                    accounts::debug_log(&app, &format!("uso: {:.0} MB, {:.1}% CPU, {} processos", u.ram_mb, u.cpu_percent, u.processes));
                    let st = app.state::<Shared>();
                    st.0.lock().unwrap().usage = Some(u);
                    emit = true;
                }
            }
            if emit {
                accounts::emit_state(&app);
            }
        }
    });
}
