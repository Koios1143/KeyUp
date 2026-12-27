//! Only reads the Windows firewall rules to describe the situation; never adds or changes rules.
//! The user decides whether to allow access in the dialog that Windows shows.
use serde::Serialize;
#[cfg(any(windows, target_os = "linux", test))]
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[allow(dead_code)] // Every system uses only some of them.
pub enum Firewall {
    Allowed,
    Blocked,
    /** Not decided yet, Windows will ask. */
    Undecided,
    /**
     * ufw on Linux is on; reading its rules needs administrator rights, so this can only be
     * explained.
     */
    Ufw,
    /** Same as above, for firewalld. */
    Firewalld,
    /** Not checked on this system. */
    Unknown,
}

#[cfg(windows)]
pub fn status() -> Firewall {
    use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};
    let Ok(exe) = std::env::current_exe() else { return Firewall::Unknown };
    match RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(
        r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules",
    ) {
        Ok(k) => judge(k.enum_values().flatten().map(|(_, v)| v.to_string()), &exe, profile()),
        Err(_) => Firewall::Unknown,
    }
}
/// Which firewall profiles currently apply to the network adapters that phones connect through. A
/// rule may allow only one kind of network.
#[cfg(all(windows, feature = "embedded"))]
fn profile() -> Option<&'static str> {
    use ::windows::Win32::{
        Networking::NetworkListManager::{
            INetworkListManager, NLM_NETWORK_CATEGORY_DOMAIN_AUTHENTICATED,
            NLM_NETWORK_CATEGORY_PRIVATE, NetworkListManager,
        },
        System::Com::{
            CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
        },
    };
    let lan = kara_server::net::lan::adapter()?;
    // SAFETY: the interfaces are used only inside this function and are released before calling
    // CoUninitialize; if the thread was already initialized another way, that is reused.
    unsafe {
        let ours = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let find = || {
            let m: INetworkListManager =
                CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL).ok()?;
            let all = m.GetNetworkConnections().ok()?;
            loop {
                let mut one = [None];
                all.Next(&mut one, None).ok()?;
                let c = one[0].take()?;
                if c.GetAdapterId().ok()?.to_u128() != lan {
                    continue;
                }
                return Some(match c.GetNetwork().ok()?.GetCategory().ok()? {
                    NLM_NETWORK_CATEGORY_PRIVATE => "Private",
                    NLM_NETWORK_CATEGORY_DOMAIN_AUTHENTICATED => "Domain",
                    _ => "Public",
                });
            }
        };
        let r = find();
        if ours {
            CoUninitialize();
        }
        r
    }
}
#[cfg(all(windows, not(feature = "embedded")))]
fn profile() -> Option<&'static str> {
    None
}
#[cfg(target_os = "linux")]
pub fn status() -> Firewall {
    if std::fs::read_to_string("/etc/ufw/ufw.conf").is_ok_and(|c| ufw_enabled(&c)) {
        Firewall::Ufw
    } else if Path::new("/run/firewalld").exists() {
        Firewall::Firewalld
    } else {
        Firewall::Unknown
    }
}
#[cfg(not(any(windows, target_os = "linux")))]
pub fn status() -> Firewall {
    Firewall::Unknown
}
#[cfg(any(target_os = "linux", test))]
fn ufw_enabled(conf: &str) -> bool {
    conf.lines().any(|l| l.trim().eq_ignore_ascii_case("ENABLED=yes"))
}

/// A rule looks like `v2.31|Action=Allow|Active=TRUE|Dir=In|…|App=C:\…\karaoke.exe|…`. Block takes
/// precedence over allow. A rule without `Profile=` applies to all networks; when `profile` is
/// unknown, every rule counts.
#[cfg(any(windows, test))]
fn judge(rules: impl Iterator<Item = String>, exe: &Path, profile: Option<&str>) -> Firewall {
    let exe = exe.to_string_lossy().to_lowercase();
    let mut found = Firewall::Undecided;
    for r in rules {
        let get = |k: &str| r.split('|').find_map(|p| p.strip_prefix(k)?.strip_prefix('='));
        if get("Active") != Some("TRUE")
            || get("Dir") != Some("In")
            || get("App").is_none_or(|a| a.trim_matches('"').to_lowercase() != exe)
        {
            continue;
        }
        let mut only = r.split('|').filter_map(|p| p.strip_prefix("Profile=")).peekable();
        if let Some(now) = profile
            && only.peek().is_some()
            && !only.any(|p| p == now)
        {
            continue;
        }
        match get("Action") {
            Some("Block") => return Firewall::Blocked,
            Some("Allow") => found = Firewall::Allowed,
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_ufw_switch() {
        assert!(ufw_enabled("# comment\nENABLED=yes\nLOGLEVEL=low\n"));
        assert!(!ufw_enabled("ENABLED=no\n") && !ufw_enabled("#ENABLED=yes\n"));
    }
    #[test]
    fn block_wins_over_allow() {
        let exe = Path::new(r"C:\Apps\karaoke.exe");
        let rule = |a: &str, dir: &str, on: &str, app: &str| {
            format!("v2.31|Action={a}|Active={on}|Dir={dir}|Protocol=6|App={app}|Name=x|")
        };
        let run = |v: Vec<String>| judge(v.into_iter(), exe, Some("Private"));
        assert_eq!(run(vec![]), Firewall::Undecided);
        assert_eq!(
            run(vec![rule("Allow", "In", "TRUE", r"c:\apps\KARAOKE.exe")]),
            Firewall::Allowed
        );
        assert_eq!(
            run(vec![
                rule("Block", "In", "TRUE", r"C:\Apps\karaoke.exe"),
                rule("Allow", "In", "TRUE", r"C:\Apps\karaoke.exe")
            ]),
            Firewall::Blocked
        );
        assert_eq!(
            run(vec![
                rule("Block", "In", "FALSE", r"C:\Apps\karaoke.exe"),
                rule("Allow", "Out", "TRUE", r"C:\Apps\karaoke.exe"),
                rule("Allow", "In", "TRUE", r"C:\Other\karaoke.exe")
            ]),
            Firewall::Undecided
        );
    }
    /// These are the two rules the system keeps when the user ticks only private networks in the
    /// Windows prompt.
    #[test]
    fn a_rule_counts_only_for_its_networks() {
        let rule = |a: &str, p: &str| {
            format!(r"v2.33|Action={a}|Active=TRUE|Dir=In|Protocol=6|{p}App=C:\k.exe|Name=x|")
        };
        let run = |p, v: &[String]| judge(v.iter().cloned(), Path::new(r"C:\k.exe"), p);
        let v = [rule("Allow", "Profile=Private|"), rule("Block", "Profile=Public|")];
        assert_eq!(
            [
                run(Some("Private"), &v),
                run(Some("Public"), &v),
                run(Some("Domain"), &v),
                run(None, &v)
            ],
            [Firewall::Allowed, Firewall::Blocked, Firewall::Undecided, Firewall::Blocked]
        );
        assert_eq!(
            run(Some("Domain"), &[rule("Allow", "Profile=Domain|Profile=Private|")]),
            Firewall::Allowed
        );
        assert_eq!(run(Some("Public"), &[rule("Allow", "")]), Firewall::Allowed);
    }
}
