//! Where a WebSocket of an app may go, by its grants and by the addresses behind its name.
use exact_service_http::SocketGrants;
use std::net::{IpAddr, Ipv4Addr};

const FEED: &str = "net.websocket wss://feed.test";

/// The addresses of a connection to `url`. `PRIVATE` stands for an address of a private network.
fn dials(grants: &[&str], url: &str, ips: &[&str]) -> Result<Vec<String>, String> {
    let private = Ipv4Addr::new(10, 0, 0, 1).to_string();
    let real = |text: &&str| text.replace("PRIVATE", &private);
    let lines: Vec<_> = grants.iter().map(real).collect();
    let ips: Vec<IpAddr> = ips.iter().map(|ip| real(ip).parse().unwrap()).collect();
    let addresses = SocketGrants::parse(&lines)?.addresses(url, |_| Ok(ips))?;
    let named = |a: &std::net::SocketAddr| a.to_string().replace(&private, "PRIVATE");
    Ok(addresses.iter().map(named).collect())
}

#[test]
fn a_socket_dials_the_addresses_that_its_grants_admit() {
    for (grants, url, ips, dialed) in [
        (
            &[FEED][..],
            "wss://feed.test/a",
            &["1.1.1.1", "2606:4700::1"][..],
            &["1.1.1.1:443", "[2606:4700::1]:443"][..],
        ),
        (
            &[FEED, "net.websocket local-network"],
            "wss://feed.test",
            &["PRIVATE"],
            &["PRIVATE:443"],
        ),
        (
            &[FEED, "net.websocket wss://PRIVATE"],
            "wss://feed.test",
            &["PRIVATE"],
            &["PRIVATE:443"],
        ),
        (
            &["net.websocket ws://127.0.0.1:3210"],
            "ws://127.0.0.1:3210",
            &["127.0.0.1"],
            &["127.0.0.1:3210"],
        ),
    ] {
        assert_eq!(dials(grants, url, ips).unwrap(), dialed, "{url}");
    }
}

#[test]
fn a_socket_refuses_every_other_address() {
    let every = &[FEED, "net.websocket local-network development"][..];
    for (grants, ips, why) in [
        (
            &[FEED][..],
            &["PRIVATE"][..],
            "Add `net.websocket local-network`",
        ),
        (
            &[FEED],
            &["1.1.1.1", "PRIVATE"],
            "Add `net.websocket local-network`",
        ),
        (&[FEED], &["127.0.0.1"], "outside `grants`"),
        (&[FEED], &["::ffff:127.0.0.1"], "outside `grants`"),
        (&[FEED], &["100.64.0.1"], "outside `grants`"),
        // The grant of another capability, port or scheme.
        (&[FEED, "net.fetch https://PRIVATE"], &["PRIVATE"], "Add"),
        (
            &[FEED, "net.websocket wss://PRIVATE:8443"],
            &["PRIVATE"],
            "Add",
        ),
        (every, &["169.254.169.254"], "outside `grants`"),
        (
            &[FEED, "net.websocket wss://169.254.169.254"],
            &["169.254.169.254"],
            "outside `grants`",
        ),
        (
            &[FEED, "net.websocket wss://100.100.100.200"],
            &["100.100.100.200"],
            "outside `grants`",
        ),
        (every, &["100.100.100.200"], "outside `grants`"),
        (every, &["fd00:ec2::254"], "outside `grants`"),
        (
            &["net.websocket wss://other.test"],
            &["1.1.1.1"],
            "no `net.websocket` line",
        ),
        (
            &["net.fetch https://feed.test"],
            &["1.1.1.1"],
            "no `net.websocket` line",
        ),
        (&[FEED], &[], "no addresses"),
    ] {
        let refused = dials(grants, "wss://feed.test", ips).unwrap_err();
        assert!(refused.contains(why), "{ips:?}: {refused}");
    }
}
