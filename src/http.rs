use std::sync::Mutex;
use std::time::{Duration, Instant};

use ureq::Agent;
use ureq::tls::{TlsConfig, TlsProvider};

use crate::proxy;

pub const JSON_LIMIT: u64 = 8 * 1024 * 1024;
pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
pub const IMAGE_LIMIT: u64 = 2 * 1024 * 1024;

const PROXY_CHECK: Duration = Duration::from_secs(3);
/// Matches the parallel artwork downloads, so each keeps its connection.
const IDLE_PER_HOST: usize = 8;

struct Shared {
    agent: Agent,
    system: Option<proxy::System>,
    checked: Instant,
}

/// The shared agent. It follows the system proxy, which a VPN app can switch at any time.
pub fn agent() -> Agent {
    static SHARED: Mutex<Option<Shared>> = Mutex::new(None);
    let mut shared = SHARED.lock().unwrap_or_else(|err| err.into_inner());
    if let Some(shared) = shared.as_ref()
        && shared.checked.elapsed() < PROXY_CHECK
    {
        return shared.agent.clone();
    }
    let system = proxy::system();
    let agent = match shared.take() {
        Some(old) if old.system == system => old.agent,
        _ => build(system.as_ref().and_then(proxy::System::proxy)),
    };
    *shared = Some(Shared {
        agent: agent.clone(),
        system,
        checked: Instant::now(),
    });
    agent
}

fn build(system: Option<ureq::Proxy>) -> Agent {
    Agent::config_builder()
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .build(),
        )
        .proxy(ureq::Proxy::try_from_env().or(system))
        .max_idle_connections(32)
        .max_idle_connections_per_host(IDLE_PER_HOST)
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent(USER_AGENT)
        .build()
        .into()
}

pub fn error(err: ureq::Error) -> crate::api::ApiError {
    match err {
        ureq::Error::StatusCode(code) => crate::api::ApiError::Status(code),
        _ => crate::api::ApiError::Network,
    }
}

fn delay(status: u16, retry_after: Option<&str>) -> Option<Duration> {
    if !matches!(status, 429 | 500 | 502 | 503 | 504) {
        return None;
    }
    match retry_after {
        Some(value) => value
            .parse::<u64>()
            .ok()
            .filter(|n| *n <= 3)
            .map(Duration::from_secs),
        None => Some(Duration::from_millis(if status == 429 {
            1000
        } else {
            300
        })),
    }
}

pub fn read_json<T: serde::de::DeserializeOwned>(
    url: &str,
    token: Option<&str>,
) -> Result<T, crate::api::ApiError> {
    read_with(url, |url| {
        let mut request = agent()
            .get(url)
            .config()
            .http_status_as_error(false)
            .build()
            .header("Accept", "application/json")
            .header("Origin", "https://soundcloud.com")
            .header("Referer", "https://soundcloud.com/");
        if let Some(token) = token {
            request = request.header("Authorization", format!("OAuth {token}"))
        }
        request.call()
    })
}

fn read_with<T: serde::de::DeserializeOwned>(
    url: &str,
    mut get: impl FnMut(&str) -> Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<T, crate::api::ApiError> {
    use crate::api::ApiError;
    for attempt in 0..=1 {
        let mut response = match get(url) {
            Ok(response) => response,
            Err(ureq::Error::Io(_)) if attempt == 0 => {
                std::thread::sleep(Duration::from_millis(300));
                continue;
            }
            Err(e) => return Err(error(e)),
        };
        let status = response.status().as_u16();
        if response.status().is_success() {
            return response
                .body_mut()
                .with_config()
                .limit(JSON_LIMIT)
                .read_json()
                .map_err(|_| ApiError::Format);
        }
        if attempt == 0
            && let Some(wait) = delay(
                status,
                response
                    .headers()
                    .get("Retry-After")
                    .and_then(|h| h.to_str().ok()),
            )
        {
            drop(response);
            std::thread::sleep(wait);
            continue;
        }
        return Err(ApiError::Status(status));
    }
    Err(ApiError::Network)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Accepts one connection, does the proxy handshake and relays it to the asked host.
    fn relay(socks: bool) -> (u16, std::thread::JoinHandle<String>) {
        use std::io::{Read, Write};
        use std::net::{TcpListener, TcpStream};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let (mut client, _) = listener.accept().unwrap();
            let target = if socks {
                let mut head = [0; 2];
                client.read_exact(&mut head).unwrap();
                client.read_exact(&mut vec![0; head[1] as usize]).unwrap();
                client.write_all(&[5, 0]).unwrap();
                let mut request = [0; 5];
                client.read_exact(&mut request).unwrap();
                assert_eq!(request[3], 3, "the proxy resolves the name");
                let mut name = vec![0; request[4] as usize];
                client.read_exact(&mut name).unwrap();
                client.read_exact(&mut [0; 2]).unwrap();
                client.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
                format!("{}:443", String::from_utf8(name).unwrap())
            } else {
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    client.read_exact(&mut byte).unwrap();
                    head.push(byte[0]);
                }
                client.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
                let head = String::from_utf8(head).unwrap();
                head.split(' ').nth(1).unwrap().to_owned()
            };
            let mut server = TcpStream::connect(&target).unwrap();
            let (mut up, mut down) = (client.try_clone().unwrap(), server.try_clone().unwrap());
            std::thread::spawn(move || std::io::copy(&mut up, &mut down));
            std::thread::spawn(move || std::io::copy(&mut server, &mut client));
            target
        });
        (port, handle)
    }

    #[test]
    #[ignore]
    fn requests_go_through_the_system_proxy() {
        for (socks, scheme) in [(false, "https"), (true, "socks")] {
            let (port, handle) = relay(socks);
            let system = proxy::System {
                server: format!("{scheme}=127.0.0.1:{port}"),
                bypass: "localhost;<local>".into(),
            };
            let response = build(system.proxy())
                .get("https://soundcloud.com/robots.txt")
                .call()
                .unwrap();
            assert_eq!(response.status(), 200);
            assert_eq!(handle.join().unwrap(), "soundcloud.com:443");
        }
    }

    #[test]
    fn rate_limited_read_retries_the_same_page_once() {
        let mut statuses = [429, 200].into_iter();
        let result: Vec<u64> = read_with("/likes?offset=second", |url| {
            assert_eq!(url, "/likes?offset=second");
            Ok(ureq::http::Response::builder()
                .status(statuses.next().unwrap())
                .header("Retry-After", "0")
                .body(ureq::Body::builder().data("[2]"))
                .unwrap())
        })
        .unwrap();
        assert_eq!(result, vec![2]);
        assert_eq!(statuses.len(), 0);
    }
    #[test]
    fn status_and_invalid_json_are_distinct() {
        use crate::api::ApiError;
        for status in [401, 403, 429, 503, 200] {
            let mut calls = 0;
            let result = read_with::<Vec<u64>>("/likes", |_| {
                calls += 1;
                Ok(ureq::http::Response::builder()
                    .status(status)
                    .header("Retry-After", "0")
                    .body(ureq::Body::builder().data("bad"))
                    .unwrap())
            });
            assert_eq!(calls, if matches!(status, 429 | 503) { 2 } else { 1 });
            if status == 200 {
                assert!(matches!(result, Err(ApiError::Format)))
            } else {
                assert!(matches!(result,Err(ApiError::Status(code)) if code==status))
            }
        }
    }
    #[test]
    fn retry_only_transient_reads() {
        assert_eq!(delay(429, Some("2")), Some(Duration::from_secs(2)));
        assert!(delay(429, Some("60")).is_none());
        for status in [401, 403, 404, 422] {
            assert!(delay(status, None).is_none())
        }
        assert!(delay(503, None).is_some());
    }
}
