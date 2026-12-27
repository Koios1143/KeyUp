//! Self-signed certificate authority, leaf certificates, user-supplied certificates, Tailscale
//! certificates.
use crate::{state::App, util::write_atomic};
use anyhow::{Context, bail};
use axum_server::tls_rustls::RustlsConfig;
use kara_core::{HttpsMode, PRODUCT_NAME};
use rcgen::*;
use std::{
    net::IpAddr,
    path::{Path, PathBuf},
    time::Duration,
};
use time::OffsetDateTime;

pub struct Paths {
    pub dir: PathBuf,
}
impl Paths {
    pub fn new(data: &Path) -> Self {
        Self { dir: data.join("tls") }
    }
    pub fn ca(&self) -> PathBuf {
        self.dir.join("ca.crt")
    }
    fn ca_key(&self) -> PathBuf {
        self.dir.join("ca.key")
    }
}
fn write_secret(p: &Path, s: &str) -> std::io::Result<()> {
    write_private(p, s.as_bytes())
}
/// Readable only by the user running the server.
pub fn write_private(p: &Path, b: &[u8]) -> std::io::Result<()> {
    write_atomic(p, b)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// Each installation generates its own certificate authority. Name constraints lock it to the local
/// network:
/// even if the private key leaks, it cannot be used to impersonate ordinary websites.
fn ca(paths: &Paths, hosts: &[String]) -> anyhow::Result<(String, KeyPair)> {
    if let (Ok(c), Ok(k)) =
        (std::fs::read_to_string(paths.ca()), std::fs::read_to_string(paths.ca_key()))
    {
        return Ok((c, KeyPair::from_pem(&k).context("ca.key")?));
    }
    let key = KeyPair::generate()?;
    let mut p = CertificateParams::default();
    p.distinguished_name = DistinguishedName::new();
    p.distinguished_name.push(
        DnType::CommonName,
        format!("{PRODUCT_NAME} Local CA {}", crate::util::hex(&crate::util::random_bytes::<3>())),
    );
    p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    p.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    p.not_before = OffsetDateTime::now_utc() - Duration::from_secs(86_400);
    p.not_after = OffsetDateTime::now_utc() + Duration::from_secs(3650 * 86_400);
    let v4 = |a: [u8; 4], n| GeneralSubtree::IpAddress(CidrSubnet::from_v4_prefix(a, n));
    let v6 = |s: &str, n| {
        s.parse::<std::net::Ipv6Addr>()
            .map(|a| GeneralSubtree::IpAddress(CidrSubnet::from_v6_prefix(a.octets(), n)))
    };
    let mut allowed = vec![
        v4([10, 0, 0, 0], 8),
        v4([172, 16, 0, 0], 12),
        v4([192, 168, 0, 0], 16),
        v4([127, 0, 0, 0], 8),
        v4([169, 254, 0, 0], 16),
        v4([100, 64, 0, 0], 10),
        v6("::1", 128)?,
        v6("fc00::", 7)?,
        v6("fe80::", 10)?,
    ];
    allowed.extend(
        ["local", "localhost"]
            .map(String::from)
            .into_iter()
            .chain(hosts.iter().filter(|h| !h.contains('.')).cloned())
            .map(GeneralSubtree::DnsName),
    );
    p.name_constraints =
        Some(NameConstraints { permitted_subtrees: allowed, excluded_subtrees: vec![] });
    let cert = p.self_signed(&key)?.pem();
    write_secret(&paths.ca_key(), &key.serialize_pem())?;
    write_atomic(&paths.ca(), cert.as_bytes())?;
    Ok((cert, key))
}
/// Issue a leaf certificate (PEM chain and private key) for the current addresses. Kept only in
/// memory and reissued on every start.
pub fn issue(data: &Path, ips: &[IpAddr], hosts: &[String]) -> anyhow::Result<(String, String)> {
    let paths = Paths::new(data);
    let (ca_pem, ca_key) = ca(&paths, hosts)?;
    let mut p = CertificateParams::default();
    p.distinguished_name = DistinguishedName::new();
    p.distinguished_name.push(DnType::CommonName, PRODUCT_NAME);
    let mut names = vec!["localhost".to_string(), "karaoke.local".into()];
    names.extend(hosts.iter().filter(|h| !h.contains('.') || h.ends_with(".local")).cloned());
    names.dedup();
    for n in names {
        p.subject_alt_names.push(SanType::DnsName(n.as_str().try_into()?));
    }
    p.subject_alt_names.push(SanType::IpAddress(IpAddr::from([127, 0, 0, 1])));
    p.subject_alt_names.extend(
        ips.iter()
            .filter(|i| i.is_ipv4() && crate::security::is_private(**i) && !i.is_loopback())
            .map(|i| SanType::IpAddress(*i)),
    );
    p.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    p.use_authority_key_identifier_extension = true;
    p.not_before = OffsetDateTime::now_utc() - Duration::from_secs(86_400);
    // Apple devices do not accept certificates longer than 398 days.
    p.not_after = OffsetDateTime::now_utc() + Duration::from_secs(390 * 86_400);
    let key = KeyPair::generate()?;
    let leaf = p.signed_by(&key, &Issuer::from_ca_cert_pem(&ca_pem, ca_key)?)?;
    Ok((format!("{}{}", leaf.pem(), ca_pem), key.serialize_pem()))
}

fn tailscale_bin() -> PathBuf {
    let win = PathBuf::from(r"C:\Program Files\Tailscale\tailscale.exe");
    let mac = PathBuf::from("/Applications/Tailscale.app/Contents/MacOS/Tailscale");
    if cfg!(windows) && win.exists() {
        win
    } else if cfg!(target_os = "macos") && mac.exists() {
        mac
    } else {
        "tailscale".into()
    }
}
async fn tailscale(args: &[&str]) -> anyhow::Result<Vec<u8>> {
    let mut c = tokio::process::Command::new(tailscale_bin());
    c.args(args).stdin(std::process::Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000);
    let out = tokio::time::timeout(Duration::from_secs(60), c.output())
        .await
        .context("tailscale_timeout")?
        .context("tailscale_missing")?;
    if !out.status.success() {
        bail!(
            "tailscale {}: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(out.stdout)
}
pub fn parse_tailscale_name(status: &[u8]) -> Option<String> {
    let v: serde_json::Value = serde_json::from_slice(status).ok()?;
    let n = v["Self"]["DNSName"].as_str()?.trim_end_matches('.');
    // CertDomains being null means the administrator has not enabled HTTPS certificates yet.
    (!n.is_empty() && v["CertDomains"].as_array().is_some_and(|a| a.iter().any(|x| x == n)))
        .then(|| n.to_ascii_lowercase())
}
/// This machine's domain name on Tailscale for which a certificate can be issued. Only reads status
/// and changes no settings.
pub async fn tailscale_name() -> Option<String> {
    parse_tailscale_name(&tailscale(&["status", "--json"]).await.ok()?)
}

pub async fn load(app: &App) -> anyhow::Result<RustlsConfig> {
    let n = app.settings().network.clone();
    let (cert, key) = match n.https {
        HttpsMode::Off => bail!("https is off"),
        HttpsMode::SelfSigned => {
            let (data, ips, hosts) =
                (app.cfg.data_dir.clone(), app.net.addresses(), app.net.names());
            tokio::task::spawn_blocking(move || issue(&data, &ips, &hosts)).await??
        }
        HttpsMode::Custom => {
            let read = |p: &Option<String>| -> anyhow::Result<String> {
                let p = p.as_deref().context("no_cert")?;
                std::fs::read_to_string(p).with_context(|| p.to_string())
            };
            (read(&n.cert_path)?, read(&n.key_path)?)
        }
        HttpsMode::Tailscale => {
            let name = tailscale_name().await.context("tailscale_not_ready")?;
            let dir = Paths::new(&app.cfg.data_dir).dir;
            std::fs::create_dir_all(&dir)?;
            let (c, k) = (dir.join("tailscale.crt"), dir.join("tailscale.key"));
            tailscale(&[
                "cert",
                "--cert-file",
                &c.to_string_lossy(),
                "--key-file",
                &k.to_string_lossy(),
                &name,
            ])
            .await?;
            app.net.set_tailscale(Some(name));
            (std::fs::read_to_string(c)?, std::fs::read_to_string(k)?)
        }
    };
    Ok(RustlsConfig::from_pem(cert.into_bytes(), key.into_bytes()).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tailscale_status() {
        let s = br#"{"Self":{"DNSName":"Box.tail1.ts.net."},"CertDomains":["Box.tail1.ts.net"]}"#;
        assert_eq!(parse_tailscale_name(s).as_deref(), Some("box.tail1.ts.net"));
        assert_eq!(
            parse_tailscale_name(br#"{"Self":{"DNSName":"a.ts.net."},"CertDomains":null}"#),
            None
        );
    }
}
