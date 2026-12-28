//! The shared outbound HTTP client: reqwest over rustls, one timeout, our
//! user agent, and no redirects (a redirect is returned as the response, so
//! a customer webhook URL or an OIDC endpoint can never bounce a request to
//! another host).
//!
//! Build one per Lambda in the composition root (`Infra`) and clone it into
//! every datasource / module impl; clones share the connection pool. Need a
//! shorter limit for one call? Use `RequestBuilder::timeout` on that request.
//!
//! [`public_client`] is the variant for URLs a customer chose (Action
//! Webhook): https only, no proxy, and every host name must resolve to
//! public addresses only ([`is_public_ip`]), checked at connect time by its
//! DNS resolver (so a DNS answer that changes after an earlier check cannot
//! reach an internal address). IP-literal hosts never reach the resolver:
//! callers check them with [`is_public_ip`] before sending.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

pub use reqwest::Client;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};

/// Per-request timeout used in production.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

fn builder(timeout: Duration) -> reqwest::ClientBuilder {
    Client::builder()
        .timeout(timeout)
        .connect_timeout(timeout.min(Duration::from_secs(5)))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("waba-watchdog/", env!("CARGO_PKG_VERSION")))
}

/// The client. `timeout` covers a whole request; connecting gets at most 5 s.
pub fn client(timeout: Duration) -> Client {
    builder(timeout)
        .build()
        .expect("static reqwest config is valid")
}

/// The client for customer-chosen URLs (SSRF guard): like [`client`], plus
/// https only, no proxy (env proxies ignored), and host names resolve to
/// public addresses only: a name with any loopback, private, link-local
/// (cloud metadata), shared, documentation, multicast or reserved address
/// fails to connect. IP-literal URLs skip DNS: check them with
/// [`is_public_ip`] first.
pub fn public_client(timeout: Duration) -> Client {
    builder(timeout)
        .https_only(true)
        .no_proxy()
        .dns_resolver(Arc::new(PublicOnly))
        .build()
        .expect("static reqwest config is valid")
}

/// Resolves with the system resolver and refuses the name unless every
/// address is public.
struct PublicOnly;

impl Resolve for PublicOnly {
    fn resolve(&self, name: Name) -> Resolving {
        let host = name.as_str().to_owned();
        Box::pin(async move {
            let addrs: Vec<SocketAddr> =
                tokio::net::lookup_host((host.as_str(), 0)).await?.collect();
            if addrs.is_empty() {
                return Err("host has no address".into());
            }
            if addrs.iter().any(|a| !is_public_ip(a.ip())) {
                return Err("host resolves to a non-public address".into());
            }
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

/// A globally routable unicast address: not unspecified, loopback,
/// private (RFC 1918, IPv6 ULA), link-local (incl. `169.254.169.254` cloud
/// metadata), shared CGNAT, documentation, benchmarking, multicast,
/// broadcast or reserved. IPv4-mapped / NAT64 / 6to4 IPv6 addresses are
/// judged by the IPv4 address inside.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => public_v4(v4),
        IpAddr::V6(v6) => public_v6(v6),
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    let blocked = a == 0 // "this network"
        || a == 10 // private
        || a == 127 // loopback
        || (a == 100 && (64..128).contains(&b)) // shared (CGNAT)
        || (a == 169 && b == 254) // link-local, cloud metadata
        || (a == 172 && (16..32).contains(&b)) // private
        || (a == 192 && b == 0 && (c == 0 || c == 2)) // IETF assignments, documentation
        || (a == 192 && b == 88 && c == 99) // 6to4 relay anycast
        || (a == 192 && b == 168) // private
        || (a == 198 && (18..20).contains(&b)) // benchmarking
        || (a == 198 && b == 51 && c == 100) // documentation
        || (a == 203 && b == 0 && c == 113) // documentation
        || a >= 224; // multicast, reserved, broadcast
    !blocked
}

fn embedded_v4(hi: u16, lo: u16) -> Ipv4Addr {
    let [a, b] = hi.to_be_bytes();
    let [c, d] = lo.to_be_bytes();
    Ipv4Addr::new(a, b, c, d)
}

fn public_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return public_v4(v4);
    }
    let s = ip.segments();
    // NAT64 (64:ff9b::/96) and 6to4 (2002::/16) carry an IPv4 address.
    if s[0] == 0x64 && s[1] == 0xff9b && s[2..6] == [0, 0, 0, 0] {
        return public_v4(embedded_v4(s[6], s[7]));
    }
    if s[0] == 0x2002 {
        return public_v4(embedded_v4(s[1], s[2]));
    }
    let blocked = ip.is_unspecified()
        || ip.is_loopback()
        || s[0..6] == [0, 0, 0, 0, 0, 0] // IPv4-compatible (deprecated)
        || (s[0] & 0xfe00) == 0xfc00 // unique local (incl. fd00:ec2::254 metadata)
        || (s[0] & 0xffc0) == 0xfe80 // link-local
        || (s[0] & 0xffc0) == 0xfec0 // site-local (deprecated)
        || (s[0] & 0xff00) == 0xff00 // multicast
        || (s[0] == 0x2001 && s[1] == 0x0db8) // documentation
        || (s[0] == 0x2001 && s[1] < 0x0200) // IETF special (Teredo, ORCHID, benchmarking)
        || (s[0] == 0x0100 && s[1..4] == [0, 0, 0]); // discard-only
    !blocked
}
