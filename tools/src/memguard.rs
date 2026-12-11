//! Fail-fast memory guard for unattended VM builds.

use std::collections::HashSet;
use std::env;
use std::fs;
use std::process::{self, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

fn notify(title: &str, message: &str, urgency: &str) {
    if env::var("OTOMEDIUS_MEMGUARD_NOTIFY").as_deref() == Ok("0") {
        return;
    }
    let _ = Command::new("notify-send")
        .args(["-a", "MEMGUARD", "-u", urgency, title, message])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

fn pct_config(name: &str, default: f64) -> f64 {
    env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn meminfo_values() -> (u64, u64, u64, u64) {
    let Ok(text) = fs::read_to_string("/proc/meminfo") else {
        return (0, 0, 0, 0);
    };
    let mut mem_total = 0;
    let mut mem_avail = 0;
    let mut swap_total = 0;
    let mut swap_free = 0;
    for line in text.lines() {
        let Some((k, rest)) = line.split_once(':') else {
            continue;
        };
        let val: u64 = rest
            .split_whitespace()
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        match k {
            "MemTotal" => mem_total = val,
            "MemAvailable" => mem_avail = val,
            "SwapTotal" => swap_total = val,
            "SwapFree" => swap_free = val,
            _ => {}
        }
    }
    (mem_total, mem_avail, swap_total, swap_free)
}

fn swap_used_mb() -> u64 {
    let (_, _, st, sf) = meminfo_values();
    st.saturating_sub(sf) / 1024
}

pub struct Guard {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Guard {
    pub fn start(label: &str) -> Option<Self> {
        if env::var("OTOMEDIUS_MEMGUARD").as_deref() == Ok("0") {
            return None;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let stop_c = Arc::clone(&stop);
        let label = label.to_string();
        let baseline = swap_used_mb();
        let handle = thread::spawn(move || {
            let mut warned = HashSet::new();
            while !stop_c.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_secs(2));
                if stop_c.load(Ordering::Relaxed) {
                    break;
                }
                let warn = pct_config("OTOMEDIUS_MEM_WARN_PCT", 20.0);
                let abort = pct_config("OTOMEDIUS_MEM_ABORT_PCT", 5.0);
                let swap_abort = pct_config("OTOMEDIUS_SWAP_ABORT_MB", 128.0);
                let (mt, ma, _, _) = meminfo_values();
                let swap_delta = swap_used_mb().saturating_sub(baseline);
                if swap_delta > 0 && warned.insert("swap".to_string()) {
                    let msg = format!("swap grew by {swap_delta} MB since start");
                    notify("MEMGUARD: WARNING", &msg, "normal");
                    eprintln!("MEMGUARD: WARNING: {msg}");
                }
                if (swap_delta as f64) > swap_abort {
                    let msg = format!("swap grew by {swap_delta} MB (limit {swap_abort:.0} MB)");
                    notify("MEMGUARD: ABORT", &msg, "critical");
                    eprintln!("MEMGUARD: ABORT: {msg}");
                    process::exit(3);
                }
                if mt > 0 {
                    let ram_pct = 100.0 * ma as f64 / mt as f64;
                    if ram_pct <= abort {
                        let msg = format!("{label} - only {ram_pct:.1}% free RAM (limit {abort:.1}%)");
                        notify("MEMGUARD: ABORT", &msg, "critical");
                        eprintln!("MEMGUARD: ABORT: {msg}");
                        process::exit(3);
                    }
                    if ram_pct <= warn && warned.insert(format!("{label}:RAM")) {
                        let msg = format!("{label} - {ram_pct:.1}% free RAM (warning at {warn:.1}%)");
                        notify("MEMGUARD: WARNING", &msg, "normal");
                        eprintln!("MEMGUARD: WARNING: {msg}");
                    }
                }
            }
        });
        Some(Self {
            stop,
            handle: Some(handle),
        })
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}
