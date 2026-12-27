//! 找出同一個區域網路的裝置連得到的位址。依網卡的種類與路由判斷，不看名稱。
use std::{collections::HashMap, net::IpAddr};

/// 越小越適合。順序：實體網卡接著路由器、其他接著路由器的網卡（Hyper-V 的外部交換器、容器）、沒有路由器的實體網卡（直接接無線基地台）、其餘。
/// VPN 也可能有預設路由，但不是實體網卡，路由的優先順序也較低。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    place: u8,
    metric: u32,
}
/// 系統對一張網卡的描述。
#[derive(Debug, Clone, Copy, Default)]
struct Card {
    /** 真的有線或無線網卡 */
    physical: bool,
    /** 點對點或通道，VPN 常用 */
    tunnel: bool,
    /** 預設路由的優先順序，數字小的先用 */
    route: Option<u32>,
}
impl Card {
    fn rank(self) -> Rank {
        let place = match (self.tunnel, self.physical, self.route.is_some()) {
            (true, ..) => 4,
            (_, true, true) => 0,
            (_, false, true) => 1,
            (_, true, false) => 2,
            _ => 3,
        };
        Rank { place, metric: self.route.unwrap_or(u32::MAX) }
    }
}

pub fn addresses() -> Vec<IpAddr> {
    let found: Vec<_> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback() && !i.is_link_local())
        .collect();
    let cards = system::cards(&found);
    let mut v: Vec<(Rank, u8, IpAddr)> = found
        .iter()
        .map(|i| {
            let ip = i.ip();
            let kind = match ip {
                IpAddr::V4(a) if a.octets()[0] == 192 => 0,
                IpAddr::V4(a) if a.is_private() => 1,
                IpAddr::V4(_) => 2,
                IpAddr::V6(_) => 3,
            };
            (cards.get(&i.name).copied().unwrap_or_default().rank(), kind, ip)
        })
        .collect();
    v.sort();
    v.dedup_by_key(|x| x.2);
    v.into_iter().map(|x| x.2).collect()
}

#[cfg(windows)]
mod system {
    use super::*;
    use windows_sys::Win32::{
        NetworkManagement::IpHelper::{
            FreeMibTable, GetIfEntry2, GetIpForwardTable2, MIB_IF_ROW2, MIB_IPFORWARD_TABLE2,
        },
        Networking::WinSock::AF_INET,
    };

    /// IANA ifType
    const PPP: u32 = 23;
    const VIRTUAL: u32 = 53;
    const TUNNEL: u32 = 131;

    pub fn cards(found: &[if_addrs::Interface]) -> HashMap<String, Card> {
        let routes = default_routes();
        found
            .iter()
            .filter_map(|i| Some((i.name.clone(), i.index?)))
            .map(|(name, index)| {
                let row = entry(index);
                let card = Card {
                    // 位元 0 是 HardwareInterface
                    physical: row
                        .as_ref()
                        .is_some_and(|r| r.InterfaceAndOperStatusFlags._bitfield & 1 != 0),
                    tunnel: row.as_ref().is_some_and(|r| matches!(r.Type, PPP | VIRTUAL | TUNNEL)),
                    route: routes.get(&index).copied(),
                };
                (name, card)
            })
            .collect()
    }
    fn entry(index: u32) -> Option<MIB_IF_ROW2> {
        let mut row = MIB_IF_ROW2 { InterfaceIndex: index, ..Default::default() };
        // SAFETY: row 是有效的可寫入結構，只需要先填好索引。
        (unsafe { GetIfEntry2(&mut row) } == 0).then_some(row)
    }
    fn default_routes() -> HashMap<u32, u32> {
        let mut out = HashMap::new();
        let mut table: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
        // SAFETY: 成功時 table 指向系統配置的表，Table 之後接著 NumEntries 列；用完交還系統，之後不再使用。
        unsafe {
            if GetIpForwardTable2(AF_INET, &mut table) != 0 || table.is_null() {
                return out;
            }
            let rows = std::slice::from_raw_parts(
                (&raw const (*table).Table)
                    .cast::<windows_sys::Win32::NetworkManagement::IpHelper::MIB_IPFORWARD_ROW2>(),
                (*table).NumEntries as usize,
            );
            for r in rows.iter().filter(|r| r.DestinationPrefix.PrefixLength == 0) {
                let m = out.entry(r.InterfaceIndex).or_insert(r.Metric);
                *m = (*m).min(r.Metric);
            }
            FreeMibTable(table.cast());
        }
        out
    }
    /// 對外提供的網卡 GUID，防火牆依它所在的網路套用設定。
    pub fn guid(ip: IpAddr) -> Option<u128> {
        let index = if_addrs::get_if_addrs().ok()?.into_iter().find(|i| i.ip() == ip)?.index?;
        let g = entry(index)?.InterfaceGuid;
        Some(
            (g.data1 as u128) << 96
                | (g.data2 as u128) << 80
                | (g.data3 as u128) << 64
                | u64::from_be_bytes(g.data4) as u128,
        )
    }
}
/// 手機連進來的那張網卡。
#[cfg(windows)]
pub fn adapter() -> Option<u128> {
    system::guid(*addresses().iter().find(|a| a.is_ipv4())?)
}

#[cfg(target_os = "linux")]
mod system {
    use super::*;
    use std::path::Path;
    pub fn cards(found: &[if_addrs::Interface]) -> HashMap<String, Card> {
        let routes =
            default_routes(&std::fs::read_to_string("/proc/net/route").unwrap_or_default());
        // 實體網卡才有 device 連結。
        found
            .iter()
            .map(|i| {
                (
                    i.name.clone(),
                    Card {
                        physical: Path::new("/sys/class/net").join(&i.name).join("device").exists(),
                        tunnel: i.is_p2p,
                        route: routes.get(&i.name).copied(),
                    },
                )
            })
            .collect()
    }
}
/// `/proc/net/route`：網卡、目的地、閘道、旗標、RefCnt、Use、優先順序、遮罩。
#[cfg(any(target_os = "linux", test))]
fn default_routes(table: &str) -> HashMap<String, u32> {
    let mut out = HashMap::new();
    for l in table.lines().skip(1) {
        let f: Vec<_> = l.split_whitespace().collect();
        if let [name, "00000000", _, _, _, _, metric, "00000000", ..] = f[..]
            && let Ok(m) = metric.parse::<u32>()
        {
            let old = out.entry(name.to_string()).or_insert(m);
            *old = (*old).min(m);
        }
    }
    out
}

#[cfg(not(any(windows, target_os = "linux")))]
mod system {
    use super::*;
    pub fn cards(found: &[if_addrs::Interface]) -> HashMap<String, Card> {
        // 不會送出任何封包，只問系統會用哪個位址連到外面。
        let out = std::net::UdpSocket::bind("0.0.0.0:0")
            .and_then(|s| {
                s.connect("192.0.2.1:9")?;
                s.local_addr()
            })
            .ok()
            .map(|a| a.ip());
        // macOS 的有線與無線網卡是 en，橋接、虛擬機與 VPN 是其他種類。
        found
            .iter()
            .map(|i| {
                (
                    i.name.clone(),
                    Card {
                        physical: i.name.starts_with("en"),
                        tunnel: i.is_p2p,
                        route: (Some(i.ip()) == out).then_some(0),
                    },
                )
            })
            .fold(HashMap::new(), |mut m, (n, c)| {
                let e: &mut Card = m.entry(n).or_insert(c);
                e.route = e.route.or(c.route);
                m
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_card_behind_the_router_comes_first() {
        let c = |physical, tunnel, route| Card { physical, tunnel, route }.rank();
        let ethernet = c(true, false, Some(256));
        // 帶著預設路由的 VPN、沒有路由的虛擬交換器、接著路由的通道
        for other in [
            c(false, false, Some(0)),
            c(false, false, None),
            c(false, true, Some(0)),
            c(true, false, None),
            c(true, false, Some(300)),
        ] {
            assert!(ethernet < other);
        }
        // Hyper-V 的外部交換器接手了網路線：位址在虛擬網卡上，仍然比 VPN 適合
        assert!(
            c(false, false, Some(256)) < c(false, false, Some(9256))
                && c(false, false, Some(256)) < c(true, false, None)
        );
        // 沒有路由器，只有無線基地台
        assert!(
            c(true, false, None) < c(false, false, None)
                && c(false, false, None) < c(false, true, None)
        );
    }
    #[test]
    fn reads_the_linux_route_table() {
        let t = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\nwlan0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\neth0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\ntun0\t00000000\t0101080A\t0003\t0\t0\t0\t00000080\t0\t0\t0\neth0\t0001A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n";
        assert_eq!(default_routes(t), HashMap::from([("wlan0".into(), 600), ("eth0".into(), 100)]));
    }
}
