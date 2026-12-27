//! 只讀取 Windows 防火牆的規則來說明狀況，不新增或修改規則。允許與否由使用者在 Windows 自己的視窗決定。
use serde::Serialize;
#[cfg(any(windows, target_os = "linux", test))]
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Firewall {
    Allowed,
    Blocked,
    /** 還沒決定，Windows 會詢問 */
    Undecided,
    /** Linux 的 ufw 開著；讀取規則需要管理員權限，所以只能說明 */
    Ufw,
    /** 同上，firewalld */
    Firewalld,
    /** 這個系統沒有檢查 */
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
/// 手機連進來的網卡，現在套用哪一組防火牆設定。規則可能只允許其中一種網路。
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
    // SAFETY: 介面只在這個函式裡使用，先釋放才呼叫 CoUninitialize；執行緒已經用別的方式初始化時沿用。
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

/// 規則是 `v2.31|Action=Allow|Active=TRUE|Dir=In|…|App=C:\…\karaoke.exe|…`。封鎖優先於允許。
/// 沒有 `Profile=` 的規則適用於所有網路；`profile` 不明時每條規則都算。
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
    /// 使用者在 Windows 的詢問裡只勾選私人網路時，系統留下這兩條規則。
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
