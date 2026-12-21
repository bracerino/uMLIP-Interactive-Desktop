//! CPU / RAM / GPU meters for the top bar.
use serde_json::json;
use std::time::Duration;
use tokio::sync::watch;

pub struct Monitor(watch::Receiver<String>);

impl Monitor {
    pub fn start() -> Self {
        let (tx, rx) = watch::channel(String::new());
        std::thread::spawn(move || {
            let mut sys = sysinfo::System::new();
            let mut has_gpu = true;
            loop {
                sys.refresh_cpu_usage();
                sys.refresh_memory();
                let gpus = if has_gpu { gpu() } else { None };
                has_gpu = gpus.is_some();
                let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
                let m = json!({"op": "stats", "cpu": sys.global_cpu_usage(), "ram": gb(sys.used_memory()),
                               "ram_total": gb(sys.total_memory()), "gpus": gpus.unwrap_or_default()});
                if tx.send(m.to_string()).is_err() { return; }
                std::thread::sleep(Duration::from_secs(2));
            }
        });
        Monitor(rx)
    }
    pub fn subscribe(&self) -> watch::Receiver<String> { self.0.clone() }
}

/// [name, load %, memory used GB, memory total GB] per GPU.
fn gpu() -> Option<Vec<serde_json::Value>> {
    let o = crate::sys::quiet(std::process::Command::new("nvidia-smi")
        .args(["--query-gpu=name,utilization.gpu,memory.used,memory.total", "--format=csv,noheader,nounits"])).output().ok()?;
    if !o.status.success() { return None; }
    Some(String::from_utf8_lossy(&o.stdout).lines().map(|l| {
        let p: Vec<&str> = l.split(',').map(str::trim).collect();
        let n = |i: usize| p.get(i).and_then(|x| x.parse::<f64>().ok()).unwrap_or(0.0);
        json!([p.first(), n(1), n(2) / 1024.0, n(3) / 1024.0])
    }).collect())
}
