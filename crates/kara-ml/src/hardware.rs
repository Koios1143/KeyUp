use kara_core::{GpuInfo, HardwareInfo, ModelTier};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::process::Command;

/// Hides the console window that Windows would open for each child process.
pub(crate) fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    cmd.stdin(std::process::Stdio::null()).kill_on_drop(true)
}

/// For work beside playback: Windows runs everything else first. Call it after [`quiet`].
pub(crate) fn in_background(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000 | 0x0000_4000); // CREATE_NO_WINDOW, BELOW_NORMAL_PRIORITY_CLASS
    cmd
}

fn nvidia_smi() -> Vec<PathBuf> {
    let mut v = vec![PathBuf::from("nvidia-smi")];
    if cfg!(windows) {
        v.push(PathBuf::from(r"C:\Windows\System32\nvidia-smi.exe"))
    } else {
        v.push(PathBuf::from("/usr/bin/nvidia-smi"))
    }
    v
}

/// NVIDIA GPUs with live free memory. Empty when there is none or the driver does not answer in 5
/// s.
pub async fn query_gpus() -> Vec<GpuInfo> {
    for exe in nvidia_smi() {
        let mut cmd = Command::new(&exe);
        quiet(&mut cmd)
            .args(["--query-gpu=name,memory.total,memory.free", "--format=csv,noheader,nounits"]);
        match tokio::time::timeout(Duration::from_secs(5), cmd.output()).await {
            Ok(Ok(out)) if out.status.success() => {
                return parse_smi(&String::from_utf8_lossy(&out.stdout));
            }
            Ok(Ok(out)) => {
                tracing::debug!(status = ?out.status, "nvidia-smi failed");
                return vec![];
            }
            Ok(Err(_)) => continue,
            Err(_) => {
                tracing::warn!("nvidia-smi timed out");
                return vec![];
            }
        }
    }
    vec![]
}

pub(crate) fn parse_smi(text: &str) -> Vec<GpuInfo> {
    text.lines()
        .filter_map(|l| {
            // The name may contain commas, so split from the right.
            let mut it = l.rsplitn(3, ',').map(str::trim);
            let free = it.next()?.parse().ok()?;
            let total = it.next()?.parse().ok()?;
            Some(GpuInfo {
                name: it.next()?.to_string(),
                vram_total_mb: total,
                vram_free_mb: free,
                cuda: true,
            })
        })
        .collect()
}

/// Free space of the volume that holds `path`, which need not exist yet.
pub fn disk_free_bytes(path: &Path) -> Option<u64> {
    on_volume(path, |d| d.available_space())
}
/// Whether the volume can hold symbolic links and junctions. FAT and exFAT, common on portable
/// disks, cannot.
pub fn supports_links(path: &Path) -> bool {
    on_volume(path, |d| d.file_system().to_string_lossy().to_lowercase())
        .is_none_or(|f| !f.contains("fat") && f != "msdos")
}
fn on_volume<T>(path: &Path, f: impl Fn(&sysinfo::Disk) -> T) -> Option<T> {
    let mut p = std::path::absolute(path).ok()?;
    while !p.exists() {
        p = p.parent()?.to_path_buf()
    }
    let p = p.canonicalize().map(strip_unc).unwrap_or(p);
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .iter()
        .filter(|d| starts_with_ci(&p, d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(f)
}
fn strip_unc(p: PathBuf) -> PathBuf {
    match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(s) if !s.starts_with("UNC") => PathBuf::from(s),
        _ => p,
    }
}
fn starts_with_ci(p: &Path, root: &Path) -> bool {
    if cfg!(windows) {
        p.to_string_lossy().to_lowercase().starts_with(&root.to_string_lossy().to_lowercase())
    } else {
        p.starts_with(root)
    }
}

/// By total rather than free VRAM: other programs come and go, and [`crate::GpuGate`] handles
/// waiting. The largest model of `Max` needs about 5.5 GB free. On an 8 GB card a game or a browser
/// is enough to make it wait for hours, so there it has to be chosen.
pub fn recommend_tier(gpus: &[GpuInfo], ram_mb: u32, threads: u32) -> ModelTier {
    let vram = gpus.iter().filter(|g| g.cuda).map(|g| g.vram_total_mb).max().unwrap_or(0);
    match vram {
        v if v >= 9_800 && ram_mb >= 15_000 => ModelTier::Max,
        v if v >= 3800 => ModelTier::Standard,
        _ if ram_mb >= 6_000 && threads >= 4 => ModelTier::Light,
        _ => ModelTier::Off,
    }
}

/// `data_dir` decides which disk is reported.
pub async fn detect_hardware(data_dir: &Path) -> HardwareInfo {
    let gpus = query_gpus().await;
    let dir = data_dir.to_path_buf();
    let (cpu, cores, threads, ram_mb, disk) = tokio::task::spawn_blocking(move || {
        use sysinfo::{CpuRefreshKind, MemoryRefreshKind, RefreshKind, System};
        let s = System::new_with_specifics(
            RefreshKind::nothing()
                .with_cpu(CpuRefreshKind::nothing())
                .with_memory(MemoryRefreshKind::nothing().with_ram()),
        );
        let cpu = s.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default();
        let threads = s.cpus().len() as u32;
        (
            cpu,
            System::physical_core_count().map_or(threads, |n| n as u32),
            threads,
            (s.total_memory() >> 20) as u32,
            disk_free_bytes(&dir).unwrap_or(0),
        )
    })
    .await
    .unwrap_or_default();
    let os = format!(
        "{} {}",
        sysinfo::System::name().unwrap_or_else(|| std::env::consts::OS.into()),
        sysinfo::System::os_version().unwrap_or_default()
    )
    .trim()
    .to_string();
    let recommended_tier = recommend_tier(&gpus, ram_mb, threads);
    HardwareInfo {
        os,
        cpu,
        cores,
        threads,
        ram_mb,
        gpus,
        disk_free_gb: (disk as f64 / (1u64 << 30) as f64) as f32,
        recommended_tier,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn gpu(mb: u32) -> GpuInfo {
        GpuInfo { name: "g".into(), vram_total_mb: mb, vram_free_mb: 0, cuda: true }
    }
    #[test]
    fn parses_smi_and_ignores_garbage() {
        let g = parse_smi(
            "NVIDIA GeForce RTX 4070 SUPER, 12282, 615\nFoo, Inc. X1, 8192, 8000\nN/A, [N/A], [N/A]\n\n",
        );
        assert_eq!(g.len(), 2);
        assert_eq!((g[0].vram_total_mb, g[0].vram_free_mb), (12282, 615));
        assert_eq!(g[1].name, "Foo, Inc. X1");
    }
    #[test]
    fn volumes() {
        assert!(supports_links(&std::env::temp_dir().join("does/not/exist")));
        assert!(disk_free_bytes(&std::env::temp_dir()).is_some_and(|b| b > 0));
    }
    #[test]
    fn tiers() {
        assert_eq!(recommend_tier(&[gpu(12282)], 32000, 16), ModelTier::Max);
        assert_eq!(recommend_tier(&[gpu(10240)], 32000, 16), ModelTier::Max);
        assert_eq!(recommend_tier(&[gpu(8192)], 32000, 16), ModelTier::Standard);
        assert_eq!(recommend_tier(&[gpu(6144)], 16000, 8), ModelTier::Standard);
        assert_eq!(recommend_tier(&[gpu(2048)], 16000, 8), ModelTier::Light);
        assert_eq!(recommend_tier(&[], 2000, 2), ModelTier::Off);
    }
    #[tokio::test]
    async fn detects_this_machine() {
        let h = detect_hardware(&std::env::temp_dir().join("does/not/exist")).await;
        assert!(
            h.cores > 0 && h.threads >= h.cores && h.ram_mb > 0 && h.disk_free_gb > 0.0,
            "{h:?}"
        );
    }
}
