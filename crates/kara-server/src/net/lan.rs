//! Find the addresses that devices on the same local network can reach. Judged by adapter type and
//! routes, not by name.
use std::{collections::HashMap, net::IpAddr};

/// Smaller is better. Order: physical adapters connected to a router, then other adapters connected
/// to a router (Hyper-V external switches, containers), then physical adapters without a router
/// (connected straight to a wireless access point), then the rest.
/// A VPN may also have a default route, but it is not a physical adapter and its route priority is
/// lower.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    place: u8,
    metric: u32,
}
/// The system's description of a network adapter.
#[derive(Debug, Clone, Copy, Default)]
struct Card {
    /** An actual wired or wireless adapter */
    physical: bool,
    /** Point-to-point or tunnel, common for VPNs */
    tunnel: bool,
    /** Priority of the default route; the lower number is used first */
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
                    // Bit 0 is HardwareInterface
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
        // SAFETY: row is a valid writable struct that only needs its index filled in first.
        (unsafe { GetIfEntry2(&mut row) } == 0).then_some(row)
    }
    fn default_routes() -> HashMap<u32, u32> {
        let mut out = HashMap::new();
        let mut table: *mut MIB_IPFORWARD_TABLE2 = std::ptr::null_mut();
        // SAFETY: on success, table points to a table allocated by the system, with NumEntries rows
        // following Table; it is returned to the system when done and not used afterwards.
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
    /// The GUID of the adapter being served on; the firewall applies settings according to the
    /// network it belongs to.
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
/// The adapter that phones connect in through.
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
        // Only physical adapters have a device link.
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
/// `/proc/net/route`: interface, destination, gateway, flags, RefCnt, Use, metric, mask.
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
        // No packet is sent; this only asks the system which address it would use to reach the
        // outside.
        let out = std::net::UdpSocket::bind("0.0.0.0:0")
            .and_then(|s| {
                s.connect("192.0.2.1:9")?;
                s.local_addr()
            })
            .ok()
            .map(|a| a.ip());
        // On macOS, wired and wireless adapters are en; bridges, virtual machines and VPNs are
        // other kinds.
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
        // A VPN carrying the default route, a virtual switch without a route, a tunnel with a route
        for other in [
            c(false, false, Some(0)),
            c(false, false, None),
            c(false, true, Some(0)),
            c(true, false, None),
            c(true, false, Some(300)),
        ] {
            assert!(ethernet < other);
        }
        // A Hyper-V external switch has taken over the network cable: the address is on the virtual
        // adapter, which is still a better choice than the VPN
        assert!(
            c(false, false, Some(256)) < c(false, false, Some(9256))
                && c(false, false, Some(256)) < c(true, false, None)
        );
        // No router, only a wireless access point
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
