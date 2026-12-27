use clap::Parser;
use kara_core::Scenario;
use kara_server::{DemoOptions, ServerConfig, profiles};
use std::{net::IpAddr, path::PathBuf};

/// 卡拉OK伺服器
#[derive(Parser)]
#[command(name = "karaoke-server", version, about)]
struct Args {
    /// 資料夾位置
    #[arg(long, env = "KARAOKE_DATA")]
    data: Option<PathBuf>,
    /// 模型資料夾
    #[arg(long, env = "KARAOKE_MODELS")]
    models: Option<PathBuf>,
    /// HTTP 埠號，覆寫設定
    #[arg(long, env = "KARAOKE_PORT")]
    port: Option<u16>,
    /// HTTPS 埠號，覆寫設定
    #[arg(long, env = "KARAOKE_HTTPS_PORT")]
    https_port: Option<u16>,
    /// 綁定位址，覆寫「區域網路」設定，例如 0.0.0.0
    #[arg(long, env = "KARAOKE_BIND")]
    bind: Option<IpAddr>,
    /// 首次啟動的情境：personal（自己唱）、console（客廳）、party（派對）、friends（跟遠方朋友）、server（伺服器）
    #[arg(long, env = "KARAOKE_SCENARIO", value_parser = scenario)]
    scenario: Option<Scenario>,
    /// 無螢幕主機：在主控台印出首次設定碼
    #[arg(long, env = "KARAOKE_HEADLESS")]
    headless: bool,
    /// 啟動後開啟瀏覽器
    #[arg(long)]
    open: bool,
    /// 示範模式：合成歌曲與虛構成績，資料與正式曲庫分開
    #[arg(long)]
    demo: bool,
    /// 示範模式停在首次設定畫面
    #[arg(long, requires = "demo")]
    demo_setup: bool,
    /// 示範模式模擬原生音訊，自動產生音高與分數
    #[arg(long, requires = "demo")]
    demo_native: bool,
    /// 網頁改由 Vite 開發伺服器提供，例如 http://localhost:5173
    #[arg(long, env = "KARAOKE_DEV_PROXY")]
    dev_proxy: Option<String>,
    /// 額外允許的主機名稱，可重複
    #[arg(long, env = "KARAOKE_ALLOW_HOST", value_delimiter = ',')]
    allow_host: Vec<String>,
    /// 額外允許跨來源呼叫 API 的網頁來源，可重複
    #[arg(long, env = "KARAOKE_ALLOW_ORIGIN", value_delimiter = ',')]
    allow_origin: Vec<String>,
    /// 不公布 karaoke.local
    #[arg(long)]
    no_mdns: bool,
    /// 不把 127.0.0.1 視為主機本人；以純 TCP 通道對外公開時使用
    #[arg(long, env = "KARAOKE_UNTRUSTED_LOOPBACK")]
    untrusted_loopback: bool,
    /// 在其他機器或容器裡的反向代理，例如 172.30.78.2，可重複。只採用它們轉送的來源位址
    #[arg(long, env = "KARAOKE_TRUSTED_PROXY", value_delimiter = ',')]
    trusted_proxy: Vec<kara_server::Range>,
    /// 反向代理轉送這些位址時視為外部，因為很多人共用它，例如 Docker 的閘道 172.30.78.1，可重複
    #[arg(long, env = "KARAOKE_SHARED_ADDRESS", value_delimiter = ',')]
    shared_address: Vec<kara_server::Range>,
    /// 清除擁有者的 PIN 後結束（忘記 PIN 時在主機上執行）
    #[arg(long)]
    reset_owner_pin: bool,
}
fn scenario(s: &str) -> Result<Scenario, String> {
    serde_json::from_value(serde_json::Value::String(s.into()))
        .map_err(|_| "可用值：personal、console、party、friends、server".into())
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
        println!("已清除 {n} 個擁有者的 PIN 並登出所有裝置。請在這台主機上登入後重新設定。");
        return Ok(());
    }
    if kara_ml::crt_missing() {
        tracing::error!(
            "找不到 Microsoft Visual C++ 執行階段，模型無法執行。請把 zip 裡的 msvcp140*.dll 與 vcruntime140*.dll 放在 karaoke-server.exe 旁邊。"
        );
    }
    let server = kara_server::run(c).await?;
    let info = server.info();
    println!("\n  {} {}\n  這台電腦：{}", info.name, info.version, server.local_url());
    for u in info.urls.iter().chain(&info.secure_urls).filter(|u| !u.contains("localhost")) {
        println!("  其他裝置：{u}");
    }
    println!("  API 文件：{}/api/v1/docs\n  按 Ctrl+C 結束\n", server.local_url());
    if a.open {
        let _ = webbrowser::open(&server.local_url());
    }
    stop_signal().await;
    println!("正在關閉…");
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
