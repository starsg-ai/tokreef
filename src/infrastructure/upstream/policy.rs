//! One policy for connection probes, inference and identity exchange.
use crate::error::AppError;
use reqwest::{Client, Url};
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Purpose {
    Model,
    Review,
    Sso,
}
fn blocked() -> AppError {
    AppError::BadRequest("Destination not allowed by deployment policy".into())
}

fn check_address(address: IpAddr, listed: bool) -> Result<(), AppError> {
    let address = address.to_canonical();
    if address.is_unspecified() || address.is_multicast() {
        return Err(blocked());
    }
    let restricted = match address {
        IpAddr::V4(v) => {
            let [a, b, c, _] = v.octets();
            if v.is_link_local()
                || a == 0
                || a >= 240
                || v.octets() == [100, 100, 100, 200]
                || v.octets() == [168, 63, 129, 16]
            {
                return Err(blocked());
            }
            v.is_private()
                || v.is_loopback()
                || v.is_documentation()
                || (a == 100 && (64..128).contains(&b))
                || (a == 198 && (18..=19).contains(&b))
                || (a == 192 && b == 0 && c == 0)
        }
        IpAddr::V6(v) => {
            if v.is_unicast_link_local() || v.segments()[0..4] == [0xfd00, 0xec2, 0, 0] {
                return Err(blocked());
            }
            v.segments()[0] & 0xe000 != 0x2000
                || matches!(v.segments()[0], 0x2002)
                || v.segments()[0..2] == [0x2001, 0]
        }
    };
    if restricted && !listed {
        return Err(blocked());
    }
    Ok(())
}

fn rules(url: &Url, purpose: Purpose) -> Result<bool, AppError> {
    if !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.query().is_some()
        || !matches!(url.scheme(), "https" | "http")
    {
        return Err(blocked());
    }
    let host = url.host_str().ok_or_else(blocked)?;
    let env = match purpose {
        Purpose::Model | Purpose::Review => "TOKREEF_MODEL_ORIGINS",
        Purpose::Sso => "TOKREEF_SSO_ORIGINS",
    };
    let allowed = std::env::var(env).unwrap_or_default();
    let origin = url.origin().ascii_serialization();
    let listed = allowed
        .split(',')
        .map(str::trim)
        .any(|v| v == origin || (host == "127.0.0.1" && v == "http://127.0.0.1:*" && url.scheme() == "http"));
    if !listed
        && (url.scheme() != "https"
            || matches!(purpose, Purpose::Sso)
            || host == "localhost"
            || host.ends_with(".localhost"))
    {
        return Err(blocked());
    }
    if let Ok(ip) = host.trim_matches(['[', ']']).parse() {
        check_address(ip, listed)?
    }
    Ok(listed)
}

pub fn validate(raw: &str, purpose: Purpose) -> Result<(), AppError> {
    if raw.is_empty() {
        return Ok(());
    }
    rules(&Url::parse(raw).map_err(|_| blocked())?, purpose).map(|_| ())
}

/// Pin DNS answers on the client that opens this connection. No ambient proxy or redirects.
pub async fn client(raw: &str, purpose: Purpose) -> Result<Client, AppError> {
    let url = Url::parse(raw).map_err(|_| blocked())?;
    let listed = rules(&url, purpose)?;
    let host = url.host_str().ok_or_else(blocked)?.trim_matches(['[', ']']);
    let port = url.port_or_known_default().ok_or_else(blocked)?;
    let mut addresses = Vec::new();
    if host.parse::<IpAddr>().is_err() {
        let addrs: Vec<SocketAddr> =
            tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host((host, port)))
                .await
                .map_err(|_| AppError::UpstreamTimeout)?
                .map_err(|_| AppError::UpstreamError("DNS unavailable".into()))?
                .collect();
        if addrs.is_empty() {
            return Err(blocked());
        }
        for addr in &addrs {
            check_address(addr.ip(), listed)?
        }
        addresses = addrs;
    }
    // Validate DNS on every request. A changed answer must not reuse an old pool.
    type PoolKey = (Purpose, String, Vec<SocketAddr>);
    static CLIENTS: std::sync::OnceLock<moka::future::Cache<PoolKey, Client>> = std::sync::OnceLock::new();
    let clients = CLIENTS.get_or_init(|| {
        moka::future::Cache::builder()
            .max_capacity(64)
            .time_to_live(Duration::from_secs(600))
            .build()
    });
    let key = (purpose, url.origin().ascii_serialization(), addresses.clone());
    let host = host.to_owned();
    clients
        .try_get_with(key, async move {
            tokio::task::spawn_blocking(move || {
                let mut builder = Client::builder()
                    .no_proxy()
                    .retry(reqwest::retry::never())
                    .redirect(reqwest::redirect::Policy::none())
                    .connect_timeout(Duration::from_secs(10));
                if !addresses.is_empty() {
                    builder = builder.resolve_to_addrs(&host, &addresses);
                }
                builder.build().map_err(|_| ())
            })
            .await
            .map_err(|_| ())?
        })
        .await
        .map_err(|_| AppError::PolicyUnavailable)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_requires_explicit_policy_and_metadata_is_always_blocked() {
        for ip in ["127.0.0.1", "::1", "::ffff:10.1.2.3", "192.168.1.1", "fc00::1"] {
            assert!(check_address(ip.parse().unwrap(), false).is_err());
            assert!(check_address(ip.parse().unwrap(), true).is_ok());
        }
        for ip in [
            "169.254.169.254",
            "fd00:ec2::254",
            "100.100.100.200",
            "::ffff:169.254.169.254",
            "0.0.0.0",
        ] {
            assert!(check_address(ip.parse().unwrap(), true).is_err())
        }
        for url in [
            "file:///tmp",
            "https://user@example.com",
            "https://example.com/#test",
            "https://example.com/?secret=x",
        ] {
            assert!(validate(url, Purpose::Model).is_err())
        }
    }
}
