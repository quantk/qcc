//! Where a push may be sent. A device names the address and the daemon sends the
//! request, so without a check a device could have it reach what only this computer
//! can: its own services, the router, a cloud's metadata.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use url::{Host, Url};

/// Which push services the daemon may reach.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PushEndpoints {
    /// Names on the internet over `https`: what every browser gives.
    #[default]
    Public,
    /// Any address, over `http` too: for a stand-in push service on this computer. Only
    /// a program that builds its own [`crate::Config`], as the tests do, can ask for it;
    /// `qccd` has no option for it.
    Anywhere,
}

const MAX_LEN: usize = 4096;

impl PushEndpoints {
    pub(super) fn check(self, endpoint: &str) -> Result<Url, String> {
        if endpoint.len() > MAX_LEN {
            return Err("the endpoint is too long".into());
        }
        let url = Url::parse(endpoint).map_err(|_| "the endpoint is not a URL")?;
        if self == Self::Anywhere {
            return Ok(url);
        }
        if url.scheme() != "https" {
            return Err("the endpoint is not https".into());
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("the endpoint has a user name or a password".into());
        }
        match url.host() {
            // An address would go past the resolver, and no push service gives one.
            Some(Host::Domain(name)) if !is_local_name(name) => Ok(url),
            _ => Err("the endpoint is not a public host name".into()),
        }
    }
}

fn is_local_name(name: &str) -> bool {
    let name = name.trim_end_matches('.');
    !name.contains('.')
        || ["localhost", "local", "internal", "lan"]
            .iter()
            .any(|zone| name.rsplit('.').next().is_some_and(|last| last.eq_ignore_ascii_case(zone)))
}

/// Gives the HTTP client only public addresses of a name. The check is here, where the
/// address to connect to comes from, so a name cannot answer one thing to a check and
/// another to the connection.
pub(super) struct PublicResolver;

impl Resolve for PublicResolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found = tokio::net::lookup_host((name.as_str(), 0)).await?;
            let public: Vec<SocketAddr> = found.filter(|address| is_public(address.ip())).collect();
            if public.is_empty() {
                return Err("the push service's name leads to no public address".into());
            }
            Ok(Box::new(public.into_iter()) as Addrs)
        })
    }
}

fn is_public(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => is_public_v4(address),
        IpAddr::V6(address) => is_public_v6(address),
    }
}

/// 198.18.0.0/15, set aside for benchmarks, passes: VPN clients that take over DNS answer
/// with addresses of it for every name, and nothing else lives there.
fn is_public_v4(address: Ipv4Addr) -> bool {
    let [a, b, c, _] = address.octets();
    !(a == 0
        || a >= 240
        || address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_multicast()
        || address.is_documentation()
        // Carrier-grade NAT, where Tailscale lives too.
        || (a == 100 && (64..128).contains(&b))
        || (a == 192 && b == 0 && c == 0))
}

fn is_public_v6(address: Ipv6Addr) -> bool {
    let segments = address.segments();
    let embedded = |high: u16, low: u16| {
        let [a, b] = high.to_be_bytes();
        let [c, d] = low.to_be_bytes();
        is_public_v4(Ipv4Addr::new(a, b, c, d))
    };
    match segments {
        // An IPv4 address in IPv6 form: mapped, by NAT64, by 6to4.
        [0, 0, 0, 0, 0, 0xffff, high, low] => embedded(high, low),
        [0x64, 0xff9b, 0, 0, 0, 0, high, low] => embedded(high, low),
        [0x2002, high, low, ..] => embedded(high, low),
        [0x2001, 0xdb8, ..] => false,
        // Global unicast; loopback, link-local, unique local and multicast lie outside it.
        [first, ..] => first & 0xe000 == 0x2000,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_endpoints_of_browsers_are_taken() {
        for endpoint in [
            "https://fcm.googleapis.com/fcm/send/abc:APA91b",
            "https://updates.push.services.mozilla.com/wpush/v2/gAAAA",
            "https://web.push.apple.com/QGqs",
            "https://wns2-par02p.notify.windows.com/w/?token=BQYAAA",
        ] {
            assert!(PushEndpoints::Public.check(endpoint).is_ok(), "{endpoint}");
        }
    }

    #[test]
    fn endpoints_that_lead_inside_are_refused() {
        for endpoint in [
            "http://fcm.googleapis.com/fcm/send/abc",
            "https://127.0.0.1/x",
            "https://127.1/x",
            "https://2130706433/x",
            "https://0x7f.1/x",
            "https://192.168.1.1/x",
            "https://8.8.8.8/x",
            "https://[::1]/x",
            "https://localhost/x",
            "https://LOCALHOST./x",
            "https://a.localhost/x",
            "https://nas/x",
            "https://nas.local/x",
            "https://metadata.google.internal/x",
            "https://user:secret@push.example.com/x",
            "https://user@push.example.com/x",
            "file:///etc/passwd",
            "unix:/run/user/1000/bus",
            "push.example.com/x",
            "",
        ] {
            assert!(PushEndpoints::Public.check(endpoint).is_err(), "{endpoint}");
        }
        let long = format!("https://push.example.com/{}", "x".repeat(MAX_LEN));
        assert!(PushEndpoints::Public.check(&long).is_err());
    }

    #[test]
    fn only_public_addresses_are_connected_to() {
        for (address, public) in [
            ("142.250.74.106", true),
            ("198.18.0.7", true),
            ("2a00:1450:4010:c0f::5f", true),
            ("::ffff:142.250.74.106", true),
            ("64:ff9b::142.250.74.106", true),
            ("0.0.0.0", false),
            ("10.0.0.1", false),
            ("100.100.100.100", false),
            ("127.0.0.53", false),
            ("169.254.169.254", false),
            ("172.20.0.1", false),
            ("192.0.0.8", false),
            ("192.168.1.135", false),
            ("224.0.0.251", false),
            ("255.255.255.255", false),
            ("::", false),
            ("::1", false),
            ("::ffff:127.0.0.1", false),
            ("::ffff:192.168.1.1", false),
            ("64:ff9b::10.0.0.1", false),
            ("2002:c0a8:0101::1", false),
            ("2001:db8::1", false),
            ("fd00::1", false),
            ("fe80::1", false),
            ("ff02::1", false),
        ] {
            assert_eq!(is_public(address.parse().unwrap()), public, "{address}");
        }
    }

    #[tokio::test]
    async fn a_name_that_leads_to_this_computer_resolves_to_nothing() {
        let name = "localhost".parse().unwrap();
        assert!(PublicResolver.resolve(name).await.is_err());
    }
}
