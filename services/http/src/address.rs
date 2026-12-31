//! Resolved-IP classification and local-network checks for HTTP requests and WebSockets.
use crate::{CarrierError, LOCAL_NETWORK_GRANT, SOCKET_LOCAL_NETWORK_GRANT};
use exact_grants::policy::APP_PRINCIPAL;
use exact_grants::{is_cloud_metadata, is_local_network, Grant, HttpMethod, Origin};
use exact_service_authority::{sanitize_summary, CapSecSession, DenialReason, DenialRecord};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// Validate every resolved IP for `origin` against cloud-metadata and private-network grants and
/// choose the preferred address (also usable from a pooled transport's connect-time resolver).
pub fn check_resolved_ips(
    session: &CapSecSession,
    principal: &str,
    origin: &Origin,
    method: HttpMethod,
    ips: &[IpAddr],
) -> Result<IpAddr, CarrierError> {
    if ips.is_empty() {
        return Err(CarrierError::Transport(
            "DNS resolution returned no addresses".into(),
        ));
    }
    for &ip in ips {
        if let Err(suggested_minimal_grant) =
            check_resolved_ip(session, principal, origin, method, ip)
        {
            let denial = DenialRecord {
                turn_id: session.turn_id(),
                principal: principal.to_string(),
                cap: if socket(origin) {
                    "net.websocket"
                } else {
                    "net.fetch"
                }
                .into(),
                operation_summary: sanitize_summary(&format!(
                    "resolved-ip blocked {} -> {ip}",
                    origin.host
                )),
                reason: DenialReason::OutsideGrant,
                untrusted: true,
                suggested_minimal_grant,
            };
            session.emit_denial(&denial);
            return Err(CarrierError::Denied(denial));
        }
    }
    choose_address(origin, ips)
}

/// Zero-relay private/metadata address check for trusted native pooled clients: enforces the same
/// rules as [`check_resolved_ips`] whenever the URL host is an IP literal or `localhost`, and
/// refuses non-local plain HTTP hostnames without blocking connection reuse.
pub(crate) fn check_host_without_dns(
    session: &CapSecSession,
    principal: &str,
    origin: &Origin,
    method: HttpMethod,
) -> Result<(), CarrierError> {
    let bare = origin.host.trim_matches(['[', ']']);
    let literal = bare.parse::<IpAddr>().ok().or_else(|| {
        let name = bare.trim_end_matches('.');
        if name.eq_ignore_ascii_case("localhost")
            || (name.len() > ".localhost".len()
                && name[name.len() - ".localhost".len()..].eq_ignore_ascii_case(".localhost"))
        {
            Some(IpAddr::V4(Ipv4Addr::LOCALHOST))
        } else {
            None
        }
    });
    if let Some(ip) = literal {
        check_resolved_ips(session, principal, origin, method, &[ip])?;
        return Ok(());
    }
    if origin.scheme == "http" && !is_local_network(&origin.host, true) {
        return Err(CarrierError::Transport(format!(
            "Use HTTPS for {}. Plain HTTP needs a local name and a local address",
            origin.host
        )));
    }
    Ok(())
}

/// A package or session may refuse an address the app already allows.
pub(crate) fn check_resolved_ip(
    session: &CapSecSession,
    principal: &str,
    req_origin: &Origin,
    method: HttpMethod,
    ip: IpAddr,
) -> Result<(), Option<String>> {
    // The global check excludes metadata addresses, including embedded IPv4.
    // Only the remaining addresses need formatting for the grant checks.
    if is_globally_routable_ip(ip) {
        return Ok(());
    }
    // Cloud instance metadata endpoints (including CGNAT metadata 100.100.100.200)
    // are never permitted under any grant.
    if is_disallowed_metadata_ip(ip) {
        return Err(None);
    }
    let ip_host = host_of(ip);
    // Non-global resolved IP (unspecified, loopback, private, link-local, CGNAT,
    // multicast, broadcast, documentation/reserved, or IPv4-compatible IPv6): require
    // explicit matching grant across app, package, and session grants.
    let ip_origin = Origin::new(&req_origin.scheme, &ip_host, req_origin.port);
    let session_grant = session.session_grant_snapshot();
    let app_grants = &session.policy().policy().app;
    let pkg_grants = session.policy().grants_for_principal(principal);
    let admits_ip = |grants: &exact_grants::GrantSet| {
        grants.iter().any(|g| match g {
            Grant::Fetch(o) | Grant::WebSocket(o) => o == &ip_origin,
            Grant::WebSocketLocalNetwork { loopback } => {
                socket(&ip_origin) && is_local_network(&ip_host, *loopback)
            }
            Grant::FetchLocalNetwork { loopback } => {
                matches!(ip_origin.scheme.as_str(), "http" | "https")
                    && is_local_network(&ip_host, *loopback)
            }
            Grant::FetchMethods { target, methods } if methods.contains(&method) => match target {
                exact_grants::FetchTarget::Origin(o) => o == &ip_origin,
                exact_grants::FetchTarget::LocalNetwork { loopback } => {
                    matches!(ip_origin.scheme.as_str(), "http" | "https")
                        && is_local_network(&ip_host, *loopback)
                }
                _ => false,
            },
            _ => false,
        })
    };
    if !admits_ip(app_grants) {
        return Err(
            (principal == APP_PRINCIPAL && needs_local_network(req_origin, ip)).then(
                || match socket(req_origin) {
                    true => SOCKET_LOCAL_NETWORK_GRANT.into(),
                    false => LOCAL_NETWORK_GRANT.into(),
                },
            ),
        );
    }
    if !admits_ip(pkg_grants) || !admits_ip(&session_grant) {
        return Err(None);
    }
    Ok(())
}

/// The first address that the request may go to. In plain HTTP the name and the address belong to
/// the same place, this device or the local network (LLP 1133.036 D5). So no name can lead such a
/// request from one to the other, or from outside to either.
pub(crate) fn choose_address(origin: &Origin, ips: &[IpAddr]) -> Result<IpAddr, CarrierError> {
    let place = |host: &str| is_local_network(host, true).then(|| is_local_network(host, false));
    let named = place(&origin.host);
    let allowed =
        |ip: &&IpAddr| !plain(origin) || named.is_some() && named == place(&host_of(**ip));
    // The address of a link needs the interface, which `IpAddr` does not carry.
    let link = |ip: &&IpAddr| matches!(ip, IpAddr::V6(v6) if v6.is_unicast_link_local());
    let ip = ips.iter().filter(allowed).min_by_key(link);
    ip.copied().ok_or_else(|| {
        CarrierError::Transport(format!(
            "Use HTTPS for {} at {}. Plain HTTP needs a local name and a local address",
            origin.host, ips[0]
        ))
    })
}

/// Whether [`LOCAL_NETWORK_GRANT`] would let a request for `origin` go to `ip`. [`choose_address`]
/// refuses a public name in plain HTTP with the grant too.
fn needs_local_network(origin: &Origin, ip: IpAddr) -> bool {
    is_local_network(&host_of(ip), false)
        && (!plain(origin) || is_local_network(&origin.host, false))
}

fn socket(origin: &Origin) -> bool {
    matches!(origin.scheme.as_str(), "ws" | "wss")
}

/// Whether the connection has no TLS.
fn plain(origin: &Origin) -> bool {
    matches!(origin.scheme.as_str(), "http" | "ws")
}

/// Whether a redirect leaves a device that answers in plain HTTP for anything outside the local
/// network, or leads there from outside.
pub(crate) fn crosses_local_network(from: &Origin, to: &Origin) -> bool {
    let local = |origin: &Origin| is_local_network(&origin.host, false);
    let plain = |origin: &Origin| origin.scheme == "http" && local(origin);
    local(from) != local(to) && (plain(from) || plain(to))
}

/// An address as a URL writes its host.
fn host_of(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => format!("[{v6}]"),
    }
}

fn is_disallowed_metadata_ip(ip: IpAddr) -> bool {
    const CGNAT_METADATA: Ipv4Addr = Ipv4Addr::new(100, 100, 100, 200);
    let ip_host = match ip {
        IpAddr::V4(v4) => {
            if v4 == CGNAT_METADATA {
                return true;
            }
            v4.to_string()
        }
        IpAddr::V6(v6) => {
            if v6.to_ipv4_mapped() == Some(CGNAT_METADATA)
                || ipv4_compatible_v6(v6) == Some(CGNAT_METADATA)
            {
                return true;
            }
            if let Some(v4) = ipv4_compatible_v6(v6) {
                if is_cloud_metadata(&v4.to_string()) {
                    return true;
                }
            }
            format!("[{v6}]")
        }
    };
    is_cloud_metadata(&ip_host)
}

/// Deprecated RFC 4291 IPv4-compatible IPv6 (`::a.b.c.d`, excluding `::` and `::1`).
fn ipv4_compatible_v6(v6: Ipv6Addr) -> Option<Ipv4Addr> {
    let segs = v6.segments();
    if segs[0..6] == [0, 0, 0, 0, 0, 0] && (segs[6] != 0 || segs[7] > 1) {
        Some(Ipv4Addr::new(
            (segs[6] >> 8) as u8,
            segs[6] as u8,
            (segs[7] >> 8) as u8,
            segs[7] as u8,
        ))
    } else {
        None
    }
}

/// True only for globally routable unicast IPv4/IPv6 addresses per RFC 6890.
fn is_globally_routable_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_globally_routable_v4(v4),
        IpAddr::V6(v6) => is_globally_routable_v6(v6),
    }
}

fn is_globally_routable_v4(v4: Ipv4Addr) -> bool {
    let [a, b, c, _] = v4.octets();
    // 0.0.0.0/8 ("this network", RFC 1122 / RFC 6890)
    if a == 0 {
        return false;
    }
    // RFC 1918 private, 127.0.0.0/8 loopback, 169.254.0.0/16 link-local,
    // 224.0.0.0/4 multicast, 255.255.255.255 broadcast, documentation ranges.
    if v4.is_private()
        || v4.is_loopback()
        || v4.is_link_local()
        || v4.is_multicast()
        || v4.is_broadcast()
        || v4.is_documentation()
        || v4.is_unspecified()
    {
        return false;
    }
    // 100.64.0.0/10 Shared Address Space / CGNAT (RFC 6598)
    if a == 100 && (64..=127).contains(&b) {
        return false;
    }
    // 192.0.0.0/24 IETF protocol assignments (RFC 6890)
    if a == 192 && b == 0 && c == 0 {
        return false;
    }
    // 192.88.99.0/24 6to4 relay anycast (deprecated, RFC 7526)
    if a == 192 && b == 88 && c == 99 {
        return false;
    }
    // 198.18.0.0/15 benchmarking (RFC 2544)
    if a == 198 && matches!(b, 18 | 19) {
        return false;
    }
    // 240.0.0.0/4 reserved for future use (RFC 1112)
    if a >= 240 {
        return false;
    }
    true
}

fn is_globally_routable_v6(v6: Ipv6Addr) -> bool {
    if v6.is_unspecified() || v6.is_loopback() || v6.is_multicast() {
        return false;
    }
    if let Some(v4) = v6.to_ipv4_mapped() {
        return is_globally_routable_v4(v4);
    }
    if ipv4_compatible_v6(v6).is_some() {
        return false;
    }
    let s = v6.segments();
    // NAT64 well-known prefix 64:ff9b::/96 and local-use 64:ff9b:1::/48
    if s[0] == 0x0064 && s[1] == 0xff9b {
        if s[2..6] == [0, 0, 0, 0] {
            let v4 = Ipv4Addr::new((s[6] >> 8) as u8, s[6] as u8, (s[7] >> 8) as u8, s[7] as u8);
            return is_globally_routable_v4(v4);
        }
        if s[2] == 1 {
            return false;
        }
    }
    // Discard-only 100::/64 (RFC 6666)
    if s[0] == 0x0100 && s[1] == 0 && s[2] == 0 && s[3] == 0 {
        return false;
    }
    // 2001::/23 IETF protocol assignments (except Teredo/PCP/etc. non-global),
    // 2001:db8::/32 documentation (RFC 3849), 2001:2::/48 benchmarking (RFC 5180),
    // 2002::/16 6to4 (deprecated), 3fff::/20 documentation (RFC 9637)
    if s[0] == 0x2001 && (s[1] == 0x0db8 || (s[1] == 0x0002 && s[2] == 0) || s[1] < 0x0020) {
        return false;
    }
    if s[0] == 0x2002 {
        return false;
    }
    if s[0] == 0x3fff && s[1] < 0x1000 {
        return false;
    }
    // Unique local fc00::/7, link-local fe80::/10, site-local fec0::/10
    if (s[0] & 0xfe00) == 0xfc00 || (s[0] & 0xffc0) == 0xfe80 || (s[0] & 0xffc0) == 0xfec0 {
        return false;
    }
    // Only 2000::/3 is IANA global unicast space.
    (s[0] & 0xe000) == 0x2000
}
