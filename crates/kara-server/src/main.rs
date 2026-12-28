use clap::Parser;
use kara_core::Scenario;
use kara_server::{DemoOptions, ServerConfig, profiles};
use std::{net::IpAddr, path::PathBuf};

/// Karaoke server
#[derive(Parser)]
#[command(name = "karaoke-server", version, about)]
struct Args {
    /// Data folder location
    #[arg(long, env = "KARAOKE_DATA")]
    data: Option<PathBuf>,
    /// Model folder
    #[arg(long, env = "KARAOKE_MODELS")]
    models: Option<PathBuf>,
    /// HTTP port, overrides the settings
    #[arg(long, env = "KARAOKE_PORT")]
    port: Option<u16>,
    /// HTTPS port, overrides the settings
    #[arg(long, env = "KARAOKE_HTTPS_PORT")]
    https_port: Option<u16>,
    /// Bind address, overrides the "local network" setting, for example 0.0.0.0
    #[arg(long, env = "KARAOKE_BIND")]
    bind: Option<IpAddr>,
    /// Scenario for the first start: personal (sing on your own), console (living room), party,
    /// friends (with friends far away), server
    #[arg(long, env = "KARAOKE_SCENARIO", value_parser = scenario)]
    scenario: Option<Scenario>,
    /// Headless host: print the first-time setup code to the console
    #[arg(long, env = "KARAOKE_HEADLESS")]
    headless: bool,
    /// Open the browser after starting
    #[arg(long)]
    open: bool,
    /// Demo mode: synthesized songs and made-up scores, with data kept apart from the real library
    #[arg(long)]
    demo: bool,
    /// Demo mode stops at the first-time setup screen
    #[arg(long, requires = "demo")]
    demo_setup: bool,
    /// Demo mode simulates native audio and generates pitch and scores automatically
    #[arg(long, requires = "demo")]
    demo_native: bool,
    /// Serve the web app from the Vite dev server instead, for example http://localhost:5173
    #[arg(long, env = "KARAOKE_DEV_PROXY")]
    dev_proxy: Option<String>,
    /// Additional allowed host names, repeatable
    #[arg(long, env = "KARAOKE_ALLOW_HOST", value_delimiter = ',')]
    allow_host: Vec<String>,
    /// Additional web origins allowed to call the API cross-origin, repeatable
    #[arg(long, env = "KARAOKE_ALLOW_ORIGIN", value_delimiter = ',')]
    allow_origin: Vec<String>,
    /// Do not advertise karaoke.local
    #[arg(long)]
    no_mdns: bool,
    /// Do not treat 127.0.0.1 as the person at the host; use when exposing the server through a raw
    /// TCP tunnel
    #[arg(long, env = "KARAOKE_UNTRUSTED_LOOPBACK")]
    untrusted_loopback: bool,
    /// Reverse proxies on other machines or in containers, for example 172.30.78.2, repeatable.
    /// Only the source addresses they forward are trusted
    #[arg(long, env = "KARAOKE_TRUSTED_PROXY", value_delimiter = ',')]
    trusted_proxy: Vec<kara_server::Range>,
    /// Treat these addresses forwarded by the reverse proxy as external because many people share
    /// them, for example the Docker gateway 172.30.78.1, repeatable
    #[arg(long, env = "KARAOKE_SHARED_ADDRESS", value_delimiter = ',')]
    shared_address: Vec<kara_server::Range>,
    /// Clear the owner's PIN and exit (run on the host if the PIN is forgotten)
    #[arg(long)]
    reset_owner_pin: bool,
}
fn scenario(s: &str) -> Result<Scenario, String> {
    serde_json::from_value(serde_json::Value::String(s.into()))
        .map_err(|_| "use personal, console, party, friends or server".into())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,mdns_sd=warn".into()),
        )
        .with_target(false)
        .init();
    let a = Args::parse();
    let mut c = ServerConfig::from_env();
    if let Some(d) = a.data {
        if std::env::var_os("KARAOKE_MODELS").is_none() {
            c.models_dir = d.join("models");
        }
        c.data_dir = d;
    }
    if let Some(m) = a.models {
        c.models_dir = m;
    }
    (c.port, c.https_port, c.bind, c.scenario, c.headless) =
        (a.port, a.https_port, a.bind, a.scenario, a.headless);
    (c.dev_proxy, c.allow_hosts, c.allow_origins) = (a.dev_proxy, a.allow_host, a.allow_origin);
    (c.mdns, c.trust_local) = (!a.no_mdns, !a.untrusted_loopback);
    (c.trusted_proxies, c.shared_addresses) = (a.trusted_proxy, a.shared_address);
    c.demo = a.demo.then_some(DemoOptions { setup: a.demo_setup, native_audio: a.demo_native });
    if a.reset_owner_pin {
        let dir = if a.demo { c.data_dir.join("demo") } else { c.data_dir };
        let n = kara_server::db::Db::open(&dir.join("karaoke.db"))?
            .write_sync(profiles::reset_owner_pin)?;
        println!(
            "Removed the PIN of {n} owner account(s) and signed out all their devices. Sign in on this computer to set a new one."
        );
        return Ok(());
    }
    if kara_ml::crt_missing() {
        tracing::error!(
            "The Microsoft Visual C++ runtime is missing, so the models cannot run. Put msvcp140*.dll and vcruntime140*.dll from the zip next to karaoke-server.exe."
        );
    }
    let server = kara_server::run(c).await?;
    let info = server.info();
    println!("\n  {} {}\n  This computer:  {}", info.name, info.version, server.local_url());
    for u in info.urls.iter().chain(&info.secure_urls).filter(|u| !u.contains("localhost")) {
        println!("  Other devices:  {u}");
    }
    println!("  API reference:  {}/api/v1/docs\n  Press Ctrl+C to stop\n", server.local_url());
    if a.open {
        let _ = webbrowser::open(&server.local_url());
    }
    stop_signal().await;
    println!("Stopping…");
    server.shutdown().await;
    Ok(())
}
async fn stop_signal() {
    #[cfg(unix)]
    {
        let term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate());
        if let Ok(mut t) = term {
            tokio::select! { _ = tokio::signal::ctrl_c() => {} _ = t.recv() => {} }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
