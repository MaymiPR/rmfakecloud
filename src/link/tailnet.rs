//! The link over Tailscale (dispatcher 29). On the tailnet, Tailscale SSH answers port 22 and reads no keys, so the
//! link starts a dropbear of its own there: on the tailnet address alone, port 2222, keys only. The server keeps that
//! address and uses it when the tablet's own address does not answer; the host key is the same, and checked.

use super::{status, LinkError, Links};
use serde_json::{json, Value};

/// The link's own SSH port on a tablet's tailnet address.
pub const TAILNET_PORT: u16 = 2222;
/// The dispatcher that starts it.
pub const TAILNET_DISPATCHER: u32 = 29;

/// Whether Tailscale SSH itself is on, as `tailnet-ssh` says from dispatcher 59: yes, no, or unknown.
fn tssh_of(stdout: &str) -> &'static str {
    let said = stdout.lines().last().and_then(|l| l.strip_prefix("homecloud-link tailnet-ssh ")).unwrap_or("");
    match said.split_whitespace().find_map(|kv| kv.strip_prefix("tssh=")) {
        Some("yes") => "yes",
        Some("no") => "no",
        _ => "unknown",
    }
}

/// What `tailnet-ssh` says: whether its hook is there, whether its unit runs, and the address it serves.
pub(super) fn state_of(stdout: &str) -> Option<(bool, String, String)> {
    let said = stdout.lines().last()?.strip_prefix("homecloud-link tailnet-ssh ")?;
    let f: std::collections::BTreeMap<&str, &str> = said.split_whitespace().filter_map(|kv| kv.split_once('=')).collect();
    let address = f.get("address").copied().unwrap_or("");
    let valid = address.rsplit_once(':').is_some_and(|(ip, port)| port == TAILNET_PORT.to_string() && ip.parse::<std::net::Ipv4Addr>().is_ok_and(|v| super::tailscale(v.into()))
        // the tests' stand-in tablets listen on the loopback address
        || cfg!(test) && ip == "127.0.0.1");
    Some((f.get("hook") == Some(&"yes"), f.get("unit").copied().unwrap_or("").to_string(), if valid { address.to_string() } else { String::new() }))
}

/// The address this server would send to `ip` from: nothing is sent, a UDP socket only picks its route.
pub fn route_from(ip: std::net::IpAddr) -> Option<std::net::IpAddr> {
    let socket = std::net::UdpSocket::bind(if ip.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).ok()?;
    socket.connect((ip, TAILNET_PORT)).ok()?;
    socket.local_addr().ok().map(|l| l.ip())
}

/// Tailscale's own IPv6 network, which every node's Tailscale interface holds an address in, beside its 100.x one.
const TAILSCALE_V6: u128 = 0xfd7a_115c_a1e0 << 80;

/// Whether one of this machine's interfaces holds a Tailscale IPv6 address (fd7a:115c:a1e0::/48), as a Tailscale
/// interface does: Linux's `/proc/net/if_inet6`.
pub fn has_tailnet_address() -> bool {
    std::fs::read_to_string("/proc/net/if_inet6").is_ok_and(|t| tailnet_in_if_inet6(&t))
}

pub(super) fn tailnet_in_if_inet6(table: &str) -> bool {
    table.lines().filter_map(|l| u128::from_str_radix(l.split_whitespace().next()?, 16).ok()).any(|a| a >> 80 == TAILSCALE_V6 >> 80)
}

impl Links {
    /// Switches the link's own port on the tailnet on or off, or reads it (`on`, `off`, `state`). Switched on, the
    /// server reaches the tablet there with its own key and the pinned host key before it keeps the address.
    pub async fn tailnet(&self, device: &str, what: &str) -> Result<Value, LinkError> {
        if !matches!(what, "on" | "off" | "state") {
            return Err(LinkError::Refused("on, off or state".into()));
        }
        let _held = self.hold(device)?;
        let mut info = self.info(device).filter(|i| i.linked).ok_or(LinkError::NotLinked)?;
        let key = self.key(device)?;
        let mut conn = Self::reach(&info).await?;
        conn.key(&key).await?;
        let (_, dispatcher, _) = status(&mut conn).await?;
        if dispatcher < TAILNET_DISPATCHER {
            conn.close().await;
            return Err(LinkError::Outdated);
        }
        let out = conn.run(&format!("tailnet-ssh {what}"), b"").await;
        conn.close().await;
        let out = out?;
        if what != "state" {
            tracing::info!(target: "audit", "tablet link: tailnet-ssh {what} of device {device}: {}", if out.code == Some(0) { "ok" } else { "failed" });
        }
        if out.code != Some(0) {
            let said = out.stderr.trim().trim_start_matches("homecloud-link: ").to_string();
            return Err(if out.code == Some(2) { LinkError::Refused(said) } else { LinkError::Failed(said) });
        }
        let (hooked, unit, address) = state_of(&out.stdout).ok_or_else(|| LinkError::Failed("the tablet did not say how its tailnet port is".into()))?;
        let mut reached = false;
        if what == "on" {
            if address.is_empty() || unit != "active" {
                return Err(LinkError::Failed("the tablet's tailnet port did not start".into()));
            }
            // reached there with the pinned host key and this server's key before it is kept
            let mut there = info.clone();
            there.address = address.clone();
            there.tailnet = String::new();
            let mut conn = Self::reach(&there).await?;
            conn.key(&key).await?;
            status(&mut conn).await?;
            conn.close().await;
            reached = true;
        }
        let keep = if what == "off" || !hooked { String::new() } else if address.is_empty() { info.tailnet.clone() } else { address.clone() };
        if keep != info.tailnet {
            info.tailnet = keep;
            self.save(device, &info)?;
        }
        Ok(json!({"on": hooked, "running": unit == "active", "address": address, "reached": reached, "tssh": tssh_of(&out.stdout)}))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_a_tailnet_address_on_the_links_port_is_kept() {
        let state = super::state_of;
        assert_eq!(state("homecloud-link tailnet-ssh hook=yes unit=active address=100.100.1.2:2222"), Some((true, "active".into(), "100.100.1.2:2222".into())));
        for bad in ["192.0.2.1:2222", "100.100.1.2:22", "100.100.1.2", "example.com:2222", ""] {
            assert_eq!(state(&format!("homecloud-link tailnet-ssh hook=yes unit=active address={bad}")).unwrap().2, "", "{bad}");
        }
        assert!(state("something else").is_none());
    }
}
