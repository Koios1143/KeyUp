//! Lists audio devices. With `--probe`, opens the default devices (or `--exclusive`) for a second,
//! plays silence and prints the latencies. Nothing from the microphone is kept or printed.

use kara_audio::{Engine, list_devices};
use kara_core::{AppSettings, MicConfig, Scenario};
use std::time::Duration;

fn main() -> anyhow::Result<()> {
    for d in list_devices() {
        println!(
            "{} {} [{}] {} ch, {:?} Hz\n    {}{}",
            if d.input { "in " } else { "out" },
            d.name,
            d.host,
            d.channels,
            d.sample_rates,
            d.id,
            if d.is_default { "  (default)" } else { "" }
        );
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    if !has("--probe") {
        return Ok(());
    }
    let mut s = AppSettings::for_scenario(Scenario::Personal, String::new()).audio;
    s.exclusive = has("--exclusive");
    if !has("--no-mic") {
        s.mics = vec![MicConfig {
            id: "probe".into(),
            device_id: String::new(),
            channel: 0,
            label: String::new(),
            gain_db: 0.0,
            fx: kara_core::FxPreset::Off.fx(),
            enabled: true,
            profile_id: None,
        }];
    }
    let e = Engine::new(&s)?;
    std::thread::sleep(Duration::from_millis(1200));
    println!("{:#?}", e.status());
    Ok(())
}
