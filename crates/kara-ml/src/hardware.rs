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
                mps: false,
            })
        })
        .collect()
}

/// Memory of a Mac that is left to the system and to the program itself. The same as `MPS_KEEP_MB`
/// in runtime.py.
const MAC_KEEP_MB: u32 = 5 * 1024;
/// From here on a Mac has room for the largest models beside a browser.
const MAC_MAX_RAM_MB: u32 = 22_000;

/// The GPU of a Mac with Apple silicon, for PyTorch on Metal (MPS). It shares the RAM, of which it
/// may take two thirds and never the last [`MAC_KEEP_MB`]: 3 GB of 8, 10.7 GB of 16. PyTorch 2.14
/// needs macOS 14.
fn apple_gpu(macos: &str, chip: &str, ram_mb: u32, free_mb: u32) -> Option<GpuInfo> {
    let major: u32 = macos.split('.').next()?.trim().parse().ok()?;
    let share = (ram_mb / 3 * 2).min(ram_mb.saturating_sub(MAC_KEEP_MB));
    (major >= 14 && share > 0).then(|| GpuInfo {
        name: if chip.is_empty() { "Apple GPU".into() } else { chip.into() },
        vram_total_mb: share,
        vram_free_mb: free_mb.min(share),
        cuda: false,
        mps: true,
    })
}
/// `KARAOKE_MPS=0` leaves the GPU of a Mac alone.
fn mps_off(var: Option<&str>) -> bool {
    var.is_some_and(|v| ["0", "off", "false", "no"].contains(&v.trim().to_lowercase().as_str()))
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
/// is enough to make it wait for hours, so there it has to be chosen. On a Mac the RAM decides,
/// because everything shares it.
pub fn recommend_tier(gpus: &[GpuInfo], ram_mb: u32, threads: u32) -> ModelTier {
    let vram = gpus.iter().filter(|g| g.cuda).map(|g| g.vram_total_mb).max().unwrap_or(0);
    match vram {
        v if v >= 9_800 && ram_mb >= 15_000 => ModelTier::Max,
        v if v >= 3800 => ModelTier::Standard,
        _ if gpus.iter().any(|g| g.mps && g.vram_total_mb >= 3800) => {
            if ram_mb >= MAC_MAX_RAM_MB {
                ModelTier::Max
            } else {
                ModelTier::Standard
            }
        }
        _ if ram_mb >= 6_000 && threads >= 4 => ModelTier::Light,
        _ => ModelTier::Off,
    }
}

/// `data_dir` decides which disk is reported.
pub async fn detect_hardware(data_dir: &Path) -> HardwareInfo {
    let mut gpus = query_gpus().await;
    let dir = data_dir.to_path_buf();
    let (cpu, cores, threads, ram_mb, free_mb, disk) = tokio::task::spawn_blocking(move || {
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
            (s.available_memory() >> 20) as u32,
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
    if cfg!(all(target_os = "macos", target_arch = "aarch64"))
        && !mps_off(std::env::var("KARAOKE_MPS").ok().as_deref())
    {
        let version = sysinfo::System::os_version().unwrap_or_default();
        gpus.extend(apple_gpu(&version, &cpu, ram_mb, free_mb));
    }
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
        GpuInfo { name: "g".into(), vram_total_mb: mb, vram_free_mb: 0, cuda: true, mps: false }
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
    #[test]
    fn macs_with_apple_silicon() {
        let mac = |ram: u32| apple_gpu("15.6.1", "Apple M2", ram, 6000).unwrap();
        let g = mac(16_384);
        assert_eq!((g.name.as_str(), g.cuda, g.mps), ("Apple M2", false, true));
        assert_eq!((g.vram_total_mb, g.vram_free_mb), (10_922, 6000));
        assert_eq!((mac(8_192).vram_total_mb, mac(8_192).vram_free_mb), (3_072, 3_072));
        assert_eq!(mac(24_576).vram_total_mb, 16_384);
        let tier = |ram: u32| recommend_tier(&[mac(ram)], ram, 8);
        assert_eq!(tier(8_192), ModelTier::Light, "as without a graphics card");
        assert_eq!(tier(16_384), ModelTier::Standard);
        assert_eq!(tier(18_432), ModelTier::Standard);
        assert_eq!(tier(24_576), ModelTier::Max);
        // PyTorch 2.14 does not run on older systems, and an unknown one is not worth the risk.
        for v in ["13.7.2", "10.15", "", "x"] {
            assert_eq!(apple_gpu(v, "Apple M1", 16_384, 6000), None, "{v}");
        }
        assert!(apple_gpu("26.1", "", 16_384, 0).is_some_and(|g| g.name == "Apple GPU"));
        assert_eq!(apple_gpu("15.0", "Apple M1", 4_096, 0), None);
        assert!(mps_off(Some("0")) && mps_off(Some(" Off ")));
        assert!(!mps_off(None) && !mps_off(Some("1")) && !mps_off(Some("")));
    }
    /// Other computers of the household may run an older or newer version.
    #[test]
    fn versions_understand_each_other() {
        let old = r#"{"name":"RTX","vram_total_mb":8192,"vram_free_mb":1,"cuda":true}"#;
        let g: GpuInfo = serde_json::from_str(old).unwrap();
        assert!(g.cuda && !g.mps);
        let new = serde_json::to_value(apple_gpu("15.0", "Apple M4", 16_384, 0)).unwrap();
        assert_eq!((&new["cuda"], &new["mps"]), (&false.into(), &true.into()));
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
