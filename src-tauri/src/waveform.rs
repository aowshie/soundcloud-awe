use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter, Manager};

use crate::state::AppState;
use crate::track::is_waveform_origin;

const BINS: usize = 256;
const MAX_BYTES: usize = 512 * 1024;
const RETRY_DELAYS: [u64; 2] = [3, 10];
static HTTP: OnceLock<Result<reqwest::Client, reqwest::Error>> = OnceLock::new();

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Waveform {
    pub url: String,
    pub samples: Vec<u8>,
}

#[derive(Deserialize)]
struct Raw {
    height: Option<f64>,
    samples: Vec<f64>,
}

#[derive(Default)]
pub struct WaveformState {
    pub current: Mutex<Option<Waveform>>,
    request: Mutex<Option<Request>>,
}

struct Request {
    url: Arc<str>,
    task: JoinHandle<()>,
}

fn squeeze(raw: &Raw) -> Option<Vec<u8>> {
    let n = raw.samples.len();
    if n == 0 || n > 100_000 {
        return None;
    }
    let max = raw
        .height
        .filter(|h| *h > 0.0)
        .unwrap_or_else(|| raw.samples.iter().cloned().fold(1.0, f64::max));
    let out = (0..BINS)
        .map(|i| {
            let (a, b) = (
                i * n / BINS,
                ((i + 1) * n / BINS).max(i * n / BINS + 1).min(n),
            );
            let peak = raw.samples[a..b]
                .iter()
                .cloned()
                .filter(|v| v.is_finite())
                .fold(0.0, f64::max);
            ((peak / max).clamp(0.0, 1.0) * 255.0).round() as u8
        })
        .collect();
    Some(out)
}

fn http_client() -> Result<&'static reqwest::Client, String> {
    HTTP.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(concat!("SoundCloudDesktop/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(15))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if !is_waveform_origin(attempt.url()) {
                    attempt.error("redirect outside the waveform origin")
                } else if attempt.previous().len() >= 10 {
                    attempt.error("too many waveform redirects")
                } else {
                    attempt.follow()
                }
            }))
            .build()
    })
    .as_ref()
    .map_err(|e| e.to_string())
}

async fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let mut resp = http_client()?
        .get(url)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    if resp
        .content_length()
        .is_some_and(|len| len > MAX_BYTES as u64)
    {
        return Err("too large".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        if chunk.len() > MAX_BYTES - bytes.len() {
            return Err("too large".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let raw: Raw = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    squeeze(&raw).ok_or_else(|| "empty".into())
}

pub fn on_track(app: &AppHandle, url: Option<&str>) {
    let state = app.state::<AppState>();
    let mut requested = state.waveform.request.lock().unwrap();
    if requested.as_ref().map(|request| request.url.as_ref()) == url {
        return;
    }
    if let Some(previous) = requested.take() {
        previous.task.abort();
    }
    let Some(url) = url else { return };
    if state
        .waveform
        .current
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|wf| wf.url == url)
    {
        return;
    }

    let app = app.clone();
    let url: Arc<str> = Arc::from(url);
    let task_url = url.clone();
    let task = tauri::async_runtime::spawn(async move {
        let mut result = fetch(&task_url).await;
        for delay in RETRY_DELAYS {
            if result.is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_secs(delay)).await;
            result = fetch(&task_url).await;
        }
        match result {
            Ok(samples) => {
                let state = app.state::<AppState>();
                let requested = state.waveform.request.lock().unwrap();
                if !requested
                    .as_ref()
                    .is_some_and(|r| Arc::ptr_eq(&r.url, &task_url))
                {
                    return;
                }
                log::debug!("waveform: loaded {task_url}");
                let wf = Waveform {
                    url: task_url.to_string(),
                    samples,
                };
                *state.waveform.current.lock().unwrap() = Some(wf.clone());
                let _ = app.emit_to(crate::window::TITLEBAR, "waveform", &wf);
            }
            Err(e) => {
                log::debug!("waveform: {task_url}: {e}");
                let state = app.state::<AppState>();
                let mut requested = state.waveform.request.lock().unwrap();
                if requested.as_ref().is_some_and(|r| Arc::ptr_eq(&r.url, &task_url)) {
                    *requested = None;
                }
            }
        }
    });
    *requested = Some(Request { url, task });
}

#[cfg(test)]
mod tests {
    #[test]
    fn squeezes() {
        let raw = super::Raw {
            height: Some(100.0),
            samples: (0..1800).map(|i| (i % 100) as f64).collect(),
        };
        let s = super::squeeze(&raw).unwrap();
        assert_eq!(s.len(), super::BINS);
        assert!(s.iter().any(|v| *v > 200));
    }
}
