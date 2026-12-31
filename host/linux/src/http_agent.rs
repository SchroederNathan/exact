use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};
#[cfg(feature = "http-tls")]
use ureq::tls::{RootCerts, TlsConfig};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};

const CONNECT: Duration = Duration::from_secs(5);
const TOTAL: Duration = Duration::from_secs(15);
/// Long enough for the requests of one page, short enough for a change of network.
const KEPT: Duration = Duration::from_secs(10);

/// Keeps the addresses of a name for [`KEPT`]. ureq asks for them before each request, even one
/// that goes on with an open connection, and its own resolver starts a thread each time.
#[derive(Debug, Default)]
struct Names<R = DefaultResolver> {
    lookup: R,
    kept: Mutex<Vec<(String, Instant, ResolvedSocketAddrs)>>,
}

impl<R: Resolver> Resolver for Names<R> {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let secure = uri.scheme_str() == Some("https");
        let port = uri.port_u16().unwrap_or(if secure { 443 } else { 80 });
        let host = uri.host().unwrap_or_default();
        let bare = host.trim_start_matches('[').trim_end_matches(']');
        if let Ok(ip) = bare.parse::<IpAddr>() {
            let mut only = self.empty();
            only.push(SocketAddr::new(ip, port));
            return Ok(only);
        }
        let name = format!("{host}:{port}");
        {
            let mut kept = self.kept.lock().unwrap();
            kept.retain(|(_, since, _)| since.elapsed() < KEPT);
            if let Some((.., found)) = kept.iter().find(|(kept, ..)| *kept == name) {
                return Ok(found.clone());
            }
        }
        let found = self.lookup.resolve(uri, config, timeout)?;
        let mut kept = self.kept.lock().unwrap();
        kept.push((name, Instant::now(), found.clone()));
        Ok(found)
    }
}

/// Give a request at least the milliseconds that its source's `timeout` allows.
#[cfg(any(
    feature = "loopback",
    feature = "web-reads",
    all(target_os = "linux", feature = "reads")
))]
pub(crate) fn allow<B>(
    request: ureq::RequestBuilder<B>,
    limit: Option<u32>,
) -> ureq::RequestBuilder<B> {
    let Some(limit) = limit else { return request };
    let limit = Duration::from_millis(limit.into());
    let config = request.config().timeout_connect(Some(limit.max(CONNECT)));
    config.timeout_global(Some(limit.max(TOTAL))).build()
}

type Builder = ureq::config::ConfigBuilder<ureq::typestate::AgentScope>;

fn config() -> Builder {
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .proxy(None);
    #[cfg(feature = "http-tls")]
    let config = config.tls_config(
        TlsConfig::builder()
            .root_certs(RootCerts::PlatformVerifier)
            .build(),
    );
    config
}

pub(crate) fn agent() -> ureq::Agent {
    let config = config()
        .timeout_connect(Some(CONNECT))
        .timeout_global(Some(TOTAL));
    let (connector, names) = (
        DefaultConnector::default(),
        Names::<DefaultResolver>::default(),
    );
    ureq::Agent::with_parts(config.build(), connector, names)
}

/// An agent for one response without an end, which fails after `idle` without a byte.
#[cfg(feature = "event-streams")]
pub(crate) fn streaming(idle: Duration) -> ureq::Agent {
    let config = config()
        .timeout_resolve(Some(idle))
        .timeout_connect(Some(idle))
        .timeout_per_write(Some(idle))
        .timeout_per_read(Some(idle));
    config.build().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    use std::sync::Arc;

    #[derive(Debug, Default)]
    struct Counted(Arc<AtomicUsize>);

    impl Resolver for Counted {
        fn resolve(
            &self,
            uri: &ureq::http::Uri,
            _: &ureq::config::Config,
            _: NextTimeout,
        ) -> Result<ResolvedSocketAddrs, ureq::Error> {
            self.0.fetch_add(1, Relaxed);
            if uri.host() == Some("nowhere.test") {
                return Err(ureq::Error::HostNotFound);
            }
            let mut found = self.empty();
            found.push(([192, 0, 2, 7], uri.port_u16().unwrap_or(1)).into());
            Ok(found)
        }
    }

    #[test]
    fn a_name_is_looked_up_once_for_the_requests_of_a_page() {
        let asked = Arc::new(AtomicUsize::new(0));
        let names = Names {
            lookup: Counted(asked.clone()),
            kept: Mutex::default(),
        };
        let timeout = NextTimeout {
            after: CONNECT.into(),
            reason: ureq::Timeout::Resolve,
            ..NextTimeout::default()
        };
        let config = ureq::config::Config::default();
        let find = |url: &str| {
            let found = names.resolve(&url.parse().unwrap(), &config, timeout);
            found.map(|found| found.iter().map(ToString::to_string).collect::<Vec<_>>())
        };

        for (url, address) in [
            ("http://127.0.0.1:8974/a.jpg", "127.0.0.1:8974"),
            ("http://127.0.0.1/a.jpg", "127.0.0.1:80"),
            ("https://[::1]/a.jpg", "[::1]:443"),
        ] {
            assert_eq!(find(url).unwrap(), [address]);
        }
        assert_eq!(asked.load(Relaxed), 0);

        for port in [81, 82, 81, 82] {
            let found = find(&format!("http://pictures.test:{port}/a.jpg")).unwrap();
            assert_eq!(found, [format!("192.0.2.7:{port}")]);
        }
        assert_eq!(asked.load(Relaxed), 2);

        assert!(find("http://nowhere.test/").is_err() && find("http://nowhere.test/").is_err());
        assert_eq!(asked.load(Relaxed), 4);

        let long_ago = Instant::now().checked_sub(KEPT).unwrap();
        for (_, since, _) in names.kept.lock().unwrap().iter_mut() {
            *since = long_ago;
        }
        find("http://pictures.test:81/a.jpg").unwrap();
        assert_eq!(asked.load(Relaxed), 5);
        assert_eq!(names.kept.lock().unwrap().len(), 1);
    }
}
