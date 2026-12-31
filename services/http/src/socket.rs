//! Where a WebSocket of app code may connect, by the rules of [`check_resolved_ips`].
use crate::{check_resolved_ips, CarrierError};
use exact_grants::policy::{AppGrantPolicy, APP_PRINCIPAL};
use exact_grants::{origin_of, GrantSet, HttpMethod, Operation};
use exact_service_authority::CapSecSession;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

/// The `net.websocket` grants of a module.
pub struct SocketGrants(CapSecSession);

impl SocketGrants {
    pub fn parse(lines: &[String]) -> Result<Self, String> {
        let policy = AppGrantPolicy {
            app: GrantSet::parse(&lines.join("\n"))?,
            ..AppGrantPolicy::empty()
        };
        let policy = policy.resolve(&Default::default());
        let policy = policy.map_err(|errors| errors.join("; "))?;
        Ok(Self(CapSecSession::new(Arc::new(policy))))
    }

    /// The addresses that a connection to `url` may dial. Dial these and do not look the name up
    /// again, because a second answer can differ.
    pub fn addresses(
        &self,
        url: &str,
        resolve: impl FnOnce(&str) -> Result<Vec<IpAddr>, String>,
    ) -> Result<Vec<SocketAddr>, String> {
        let (peer, ips) = self.checked(url, resolve)?;
        Ok(ips.into_iter().map(|ip| (ip, peer.port()).into()).collect())
    }

    /// The preferred peer for a transport that dials one address.
    pub fn peer(
        &self,
        url: &str,
        resolve: impl FnOnce(&str) -> Result<Vec<IpAddr>, String>,
    ) -> Result<SocketAddr, String> {
        self.checked(url, resolve).map(|(peer, _)| peer)
    }

    fn checked(
        &self,
        url: &str,
        resolve: impl FnOnce(&str) -> Result<Vec<IpAddr>, String>,
    ) -> Result<(SocketAddr, Vec<IpAddr>), String> {
        let origin = origin_of(url)?;
        let asked = Operation::WebSocket {
            origin: origin.clone(),
        };
        if !self.0.policy().policy().app.permits(&asked) {
            return Err(format!(
                "no `net.websocket` line of `grants` admits `{}`",
                origin.host
            ));
        }
        let ips = resolve(&origin.host)?;
        // A handshake is a GET. No `net.websocket` grant names a method.
        let peer = check_resolved_ips(&self.0, APP_PRINCIPAL, &origin, HttpMethod::Get, &ips)
            .map_err(|refusal| match refusal {
                CarrierError::Denied(denial) => match denial.suggested_minimal_grant {
                    Some(grant) => {
                        format!("the address is on the local network. Add `{grant}` to `grants`")
                    }
                    None => format!("`{}` leads to an address outside `grants`", origin.host),
                },
                CarrierError::Transport(why)
                | CarrierError::InvalidInput(why)
                | CarrierError::HeapBudgetExceeded(why) => why,
            })?;
        Ok(((peer, origin.port).into(), ips))
    }
}
