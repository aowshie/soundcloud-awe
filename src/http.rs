use std::sync::OnceLock;
use std::time::Duration;

use ureq::Agent;
use ureq::tls::{TlsConfig, TlsProvider};

pub const JSON_LIMIT: u64 = 8 * 1024 * 1024;
pub const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
pub const IMAGE_LIMIT: u64 = 2 * 1024 * 1024;

pub fn agent() -> &'static Agent {
    static AGENT: OnceLock<Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        Agent::config_builder()
            .tls_config(
                TlsConfig::builder()
                    .provider(TlsProvider::NativeTls)
                    .build(),
            )
            .timeout_global(Some(Duration::from_secs(20)))
            .user_agent(USER_AGENT)
            .build()
            .into()
    })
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
