//! Signed-in credentials and access-token renewal.
//!
//! SoundCloud's web sign-in issues a short-lived JWT in the `oauth_token` cookie and a
//! single-use `oauth_refresh_token`. Each renewal returns a new pair, which must be stored
//! before the next renewal or the account is lost.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;

use super::valid_token;
use crate::http;

const TOKEN_URL: &str = "https://secure.soundcloud.com/oauth/token";
/// Renew this long before the access token expires.
const EARLY: u64 = 300;
const BACKOFF_MIN: Duration = Duration::from_secs(60);
const BACKOFF_MAX: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credentials {
    pub access: String,
    pub refresh: Option<String>,
}

impl Credentials {
    pub fn new(access: String, refresh: Option<String>) -> Option<Self> {
        valid_token(&access).then(|| Self {
            access,
            refresh: refresh.filter(|value| valid_token(value)),
        })
    }

    /// One line per token; a bare access token is the format used before refresh support.
    pub fn encode(&self) -> String {
        match &self.refresh {
            Some(refresh) => format!("{}\n{refresh}", self.access),
            None => self.access.clone(),
        }
    }

    pub fn decode(value: &str) -> Option<Self> {
        match value.split_once('\n') {
            Some((access, refresh)) => valid_token(refresh)
                .then(|| Self::new(access.to_owned(), Some(refresh.to_owned())))
                .flatten(),
            None => Self::new(value.to_owned(), None),
        }
    }

    pub fn expires_at(&self) -> Option<u64> {
        claims(&self.access)?.get("exp")?.as_u64()
    }

    /// Renew when the token is about to expire; tokens without `exp` are used until rejected.
    pub fn stale(&self, now: u64) -> bool {
        self.refresh.is_some() && self.expires_at().is_some_and(|exp| exp <= now + EARLY)
    }

    /// Stable across renewals, so per-account caches survive a new access token.
    pub fn account_key(&self) -> String {
        claims(&self.access)
            .and_then(|claims| claims.get("sub")?.as_str().map(|sub| format!("sub:{sub}")))
            .unwrap_or_else(|| self.access.clone())
    }
}

/// Decodes a JWT payload without checking its signature: only the server trusts it.
pub fn claims(token: &str) -> Option<serde_json::Map<String, serde_json::Value>> {
    let mut parts = token.split('.');
    let (_, payload, _) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || payload.len() > 4096 {
        return None;
    }
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    match serde_json::from_slice(&bytes).ok()? {
        serde_json::Value::Object(map) => Some(map),
        _ => None,
    }
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

pub enum Failure {
    /// The refresh token was refused: only signing in again helps.
    Rejected,
    /// Rate limit, server or network trouble; try later.
    Transient(Option<Duration>),
}

#[derive(serde::Deserialize)]
struct Response {
    access_token: String,
    refresh_token: Option<String>,
}

pub fn renew(
    credentials: &Credentials,
    fallback_client: impl FnOnce() -> String,
) -> Result<Credentials, Failure> {
    let refresh = credentials.refresh.as_deref().ok_or(Failure::Rejected)?;
    let client = claims(&credentials.access)
        .and_then(|claims| claims.get("client_id")?.as_str().map(str::to_owned))
        .filter(|id| id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric()))
        .unwrap_or_else(fallback_client);
    let body = format!(
        "grant_type=refresh_token&client_id={}&refresh_token={}",
        super::form_encode(&client),
        super::form_encode(refresh)
    );
    let mut response = http::agent()
        .post(TOKEN_URL)
        .config()
        .http_status_as_error(false)
        .build()
        .header("Accept", "application/json")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(body)
        .map_err(|_| Failure::Transient(None))?;
    let status = response.status().as_u16();
    if matches!(status, 400 | 401 | 403) {
        return Err(Failure::Rejected);
    }
    if !(200..300).contains(&status) {
        let wait = response
            .headers()
            .get("Retry-After")
            .and_then(|h| h.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(|s| Duration::from_secs(s.min(BACKOFF_MAX.as_secs())));
        return Err(Failure::Transient(wait));
    }
    let data: Response = response
        .body_mut()
        .with_config()
        .limit(64 * 1024)
        .read_json()
        .map_err(|_| Failure::Transient(None))?;
    // Without a new one, the old refresh token may still be valid; keep it.
    let refresh = data.refresh_token.or_else(|| credentials.refresh.clone());
    Credentials::new(data.access_token, refresh).ok_or(Failure::Transient(None))
}

/// Exponential pause after transient renewal failures.
#[derive(Default)]
pub struct Backoff {
    until: u64,
    step: Option<Duration>,
}

impl Backoff {
    pub fn waiting(&self, now: u64) -> bool {
        now < self.until
    }

    pub fn fail(&mut self, now: u64, hint: Option<Duration>) {
        let step = self
            .step
            .map_or(BACKOFF_MIN, |step| (step * 2).min(BACKOFF_MAX));
        self.step = Some(step);
        self.until = now + hint.map_or(step, |hint| hint.max(step)).as_secs();
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jwt(payload: &str) -> String {
        let encode = |s: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s);
        format!("{}.{}.sig", encode(r#"{"alg":"RS256"}"#), encode(payload))
    }

    #[test]
    fn reads_jwt_claims() {
        let token = jwt(r#"{"exp":1700000000,"client_id":"abc123","sub":"soundcloud:users:7"}"#);
        let creds = Credentials::new(token, Some("refresh-1".into())).unwrap();
        assert_eq!(creds.expires_at(), Some(1_700_000_000));
        assert!(creds.stale(1_700_000_000 - 100));
        assert!(!creds.stale(1_700_000_000 - 1000));
        assert_eq!(creds.account_key(), "sub:soundcloud:users:7");
        assert_eq!(claims("2-123456-7890-AbCdEf"), None);
        assert_eq!(claims("a.!!!.c"), None);
    }

    #[test]
    fn legacy_tokens_never_look_stale() {
        let creds = Credentials::new("2-123456-7890-AbCdEf".into(), None).unwrap();
        assert_eq!(creds.expires_at(), None);
        assert!(!creds.stale(u64::MAX / 2));
        assert_eq!(creds.account_key(), "2-123456-7890-AbCdEf");
        let expired = Credentials::new(jwt(r#"{"exp":1}"#), None).unwrap();
        assert!(!expired.stale(100), "nothing to renew with");
    }

    #[test]
    fn encoding_round_trips_and_accepts_old_files() {
        let pair = Credentials::new("2-a-b-CdEf".into(), Some("refresh.tok-en_1".into())).unwrap();
        assert_eq!(Credentials::decode(&pair.encode()), Some(pair));
        let bare = Credentials::decode("2-123456-7890-AbCdEf").unwrap();
        assert_eq!(bare.refresh, None);
        assert_eq!(bare.encode(), "2-123456-7890-AbCdEf");
        assert_eq!(Credentials::decode("2-a-b-CdEf\nbad token"), None);
        assert_eq!(Credentials::decode("2-a-b-CdEf\nx\ny"), None);
        assert_eq!(Credentials::decode("short"), None);
    }

    #[test]
    fn backoff_doubles_up_to_the_cap_and_honours_retry_after() {
        let mut backoff = Backoff::default();
        backoff.fail(1000, None);
        assert!(backoff.waiting(1059) && !backoff.waiting(1060));
        backoff.fail(1000, None);
        assert!(backoff.waiting(1119) && !backoff.waiting(1120));
        for _ in 0..10 {
            backoff.fail(1000, None);
        }
        assert!(!backoff.waiting(1900));
        backoff.reset();
        backoff.fail(1000, Some(Duration::from_secs(600)));
        assert!(backoff.waiting(1599) && !backoff.waiting(1600));
    }
}
