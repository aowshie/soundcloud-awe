use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime};

use adblock::lists::{FilterSet, ParseOptions};
#[cfg(any(windows, test))]
use adblock::request::Request;
use adblock::Engine;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

const SOURCE_URL: &str = "https://soundcloud.com/";
const LISTS: &[&str] = &[
    "https://easylist.to/easylist/easylist.txt",
    "https://easylist.to/easylist/easyprivacy.txt",
];
const UPDATE_EVERY_SECS: u64 = 3 * 24 * 3600;
const MAX_LIST_BYTES: usize = 20 * 1024 * 1024;

#[cfg(any(windows, test))]
const BUILTIN_ALLOW: &[&str] = &[
    "soundcloud.com",
    "sndcdn.com",
    "soundcloud.cloud",
    "captcha-delivery.com",
    "datadome.co",
    "hcaptcha.com",
    "recaptcha.net",
    "challenges.cloudflare.com",
    "arkoselabs.com",
    "funcaptcha.com",
    "accounts.google.com",
    "apis.google.com",
    "ssl.gstatic.com",
    "appleid.apple.com",
    "appleid.cdn-apple.com",
    "idmsa.apple.com",
    "facebook.com",
    "connect.facebook.net",
];

#[cfg(any(windows, test))]
const BUILTIN_ALLOW_PREFIX: &[&str] = &[
    "https://www.google.com/recaptcha/",
    "https://www.gstatic.com/recaptcha/",
];

const BUILTIN_RULES: &str = r#"
||adswizz.com^
||deliveryengine.adswizz.com^
||imasdk.googleapis.com^$third-party
||pubads.g.doubleclick.net^
||securepubads.g.doubleclick.net^
||googlesyndication.com^
||moatads.com^
||amazon-adsystem.com^
"#;

#[cfg(any(windows, test))]
const HOOKED_HOSTS: &[&str] = &[
    "adswizz.com", "doubleclick.net", "googlesyndication.com", "googleadservices.com",
    "adservice.google.com", "imasdk.googleapis.com", "amazon-adsystem.com", "moatads.com",
    "htlbid.com", "adnxs.com", "adsrvr.org", "pubmatic.com", "rubiconproject.com",
    "openx.net", "criteo.com", "criteo.net", "casalemedia.com", "indexww.com", "3lift.com",
    "bidswitch.net", "sharethrough.com", "smartadserver.com", "teads.tv", "yieldmo.com",
    "taboola.com", "outbrain.com", "id5-sync.com", "liadm.com", "permutive.com",
    "googletagmanager.com", "google-analytics.com", "quantserve.com", "quantcount.com",
    "scorecardresearch.com", "chartbeat.com", "hotjar.com", "clarity.ms", "bat.bing.com",
    "segment.io", "segment.com", "mparticle.com", "sentry.io", "nr-data.net",
    "js-agent.newrelic.com", "analytics.tiktok.com", "branch.io",
];

const BUILTIN_COSMETIC: &str = r#"
.l-product-banners { display: none !important; }
"#;

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Meta {
    config_hash: u64,
    downloaded_at: u64,
}

pub struct AdblockState {
    filters: RwLock<Option<Filters>>,
    enabled: AtomicBool,
    updating: AtomicBool,
    blocked: AtomicU64,
    dir: PathBuf,
}

struct Filters {
    #[cfg(any(windows, test))]
    engine: Arc<Engine>,
    cosmetic_css: String,
    downloaded_at: Option<u64>,
}

#[cfg(any(windows, test))]
fn host_of(url: &str) -> Option<&str> {
    let rest = url.split_once("://")?.1;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let host = authority.rsplit('@').next()?;
    Some(host.split(':').next().unwrap_or(host))
}

#[cfg(any(windows, test))]
fn host_matches(host: &str, domain: &str) -> bool {
    let host = host.strip_suffix('.').unwrap_or(host);
    let Some(start) = host.len().checked_sub(domain.len()) else {
        return false;
    };
    (start == 0 || host.as_bytes()[start - 1] == b'.')
        && host.get(start..).is_some_and(|suffix| suffix.eq_ignore_ascii_case(domain))
}

fn config_hash() -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    LISTS.hash(&mut h);
    BUILTIN_RULES.hash(&mut h);
    env!("CARGO_PKG_VERSION").hash(&mut h);
    h.finish()
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl AdblockState {
    pub fn new(app: &AppHandle, enabled: bool) -> Arc<Self> {
        let dir = app
            .path()
            .app_cache_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("adblock");
        let _ = std::fs::create_dir_all(&dir);
        Arc::new(Self {
            filters: RwLock::new(None),
            enabled: AtomicBool::new(enabled),
            updating: AtomicBool::new(false),
            blocked: AtomicU64::new(0),
            dir,
        })
    }

    pub fn blocked(&self) -> u64 {
        self.blocked.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }

    fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn cosmetic_css(&self) -> String {
        if !self.is_enabled() {
            return String::new();
        }
        self.filters.read().unwrap().as_ref().map_or_else(
            || BUILTIN_COSMETIC.to_owned(),
            |filters| filters.cosmetic_css.clone(),
        )
    }

    #[cfg(any(windows, test))]
    fn should_block(&self, url: &str, request_type: &str, method: &str) -> bool {
        if !self.is_enabled() || request_type == "document" {
            return false;
        }
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return false;
        }
        let Some(host) = host_of(url) else { return false };
        if BUILTIN_ALLOW.iter().any(|d| host_matches(host, d))
            || BUILTIN_ALLOW_PREFIX.iter().any(|p| url.starts_with(p))
        {
            return false;
        }
        let engine = self.filters.read().unwrap().as_ref().map(|filters| filters.engine.clone());
        let Some(engine) = engine else { return false };
        let Ok(req) = Request::new(url, SOURCE_URL, request_type, method) else { return false };
        let blocked = engine.check_network_request(&req).should_block();
        if blocked {
            self.blocked.fetch_add(1, Ordering::Relaxed);
            log::debug!("adblock: blocked {request_type} {url}");
        }
        blocked
    }

    fn install(&self, engine: Engine, downloaded_at: Option<u64>) {
        let res = engine.url_cosmetic_resources(SOURCE_URL);
        let mut selectors: Vec<_> = res.hide_selectors.into_iter().filter(|s| s.len() < 512).collect();
        selectors.sort();
        let mut cosmetic_css = BUILTIN_COSMETIC.to_owned();
        if !selectors.is_empty() {
            cosmetic_css.push_str(&selectors.join(",\n"));
            cosmetic_css.push_str(" { display: none !important; }\n");
        }
        *self.filters.write().unwrap() = Some(Filters {
            #[cfg(any(windows, test))]
            engine: Arc::new(engine),
            cosmetic_css,
            downloaded_at,
        });
    }

    fn push_css(app: &AppHandle) {
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || crate::page::push_css(&handle));
    }

    fn read_meta(&self) -> Meta {
        std::fs::read(self.dir.join("meta.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn build(lists: Vec<String>) -> Engine {
        let mut set = FilterSet::new(false);
        for text in lists {
            set.add_filter_list(text, ParseOptions::default());
        }
        set.add_filter_list(BUILTIN_RULES.to_string(), ParseOptions::default());
        Engine::new_with_filter_set(set)
    }

    async fn download() -> Result<Vec<String>, String> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("SoundCloudDesktop/", env!("CARGO_PKG_VERSION")))
            .timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| e.to_string())?;
        let mut out = Vec::with_capacity(LISTS.len());
        for &url in LISTS {
            let mut resp = http.get(url).send().await.map_err(|e| format!("{url}: {e}"))?;
            if !resp.status().is_success() {
                return Err(format!("{url}: HTTP {}", resp.status()));
            }
            let size = resp.content_length().unwrap_or_default();
            if size > MAX_LIST_BYTES as u64 {
                return Err(format!("{url}: list is too large"));
            }
            let mut bytes = Vec::with_capacity(size as usize);
            while let Some(chunk) = resp.chunk().await.map_err(|e| format!("{url}: {e}"))? {
                if chunk.len() > MAX_LIST_BYTES - bytes.len() {
                    return Err(format!("{url}: list is too large"));
                }
                bytes.extend_from_slice(&chunk);
            }
            if bytes.starts_with(b"\xef\xbb\xbf") {
                bytes.drain(..3);
            }
            let text = String::from_utf8(bytes).map_err(|e| format!("{url}: {e}"))?;
            out.push(text);
        }
        Ok(out)
    }

    pub fn start(self: &Arc<Self>, app: &AppHandle) {
        if self.updating.swap(true, Ordering::Relaxed) {
            return;
        }
        let app = app.clone();
        let this = self.clone();
        tauri::async_runtime::spawn(async move {
            let hash = config_hash();
            let cache = this.dir.join("engine.dat");

            let mut downloaded_at = this.filters.read().unwrap().as_ref()
                .and_then(|f| f.downloaded_at);
            if downloaded_at.is_none() {
                let meta = this.read_meta();
                if meta.config_hash == hash {
                    let loaded = tauri::async_runtime::spawn_blocking({
                        let cache = cache.clone();
                        move || -> Option<Engine> {
                            let bytes = std::fs::read(&cache).ok()?;
                            let mut e = Engine::default();
                            e.deserialize(&bytes).ok()?;
                            Some(e)
                        }
                    })
                    .await
                    .ok()
                    .flatten();
                    if let Some(e) = loaded {
                        downloaded_at = Some(meta.downloaded_at);
                        this.install(e, downloaded_at);
                        Self::push_css(&app);
                        log::info!("adblock: engine loaded from cache");
                    }
                }
            }

            let age = downloaded_at.and_then(|at| unix_now().checked_sub(at));
            if age.is_some_and(|s| s < UPDATE_EVERY_SECS) {
                this.updating.store(false, Ordering::Relaxed);
                return;
            }

            let no_engine = this.filters.read().unwrap().is_none();
            if no_engine {
                this.install(Self::build(Vec::new()), None);
            }

            match Self::download().await {
                Ok(lists) => {
                    let dir = this.dir.clone();
                    let built = tauri::async_runtime::spawn_blocking(move || {
                        let t = std::time::Instant::now();
                        let e = Self::build(lists);
                        log::info!("adblock: engine built in {:?}", t.elapsed());
                        let meta = Meta { config_hash: hash, downloaded_at: unix_now() };
                        let tmp_cache = dir.join("engine.tmp");
                        if let Err(err) = std::fs::write(&tmp_cache, e.serialize())
                            .and_then(|_| std::fs::rename(tmp_cache, cache))
                            .and_then(|_| std::fs::write(dir.join("meta.json"), serde_json::to_vec(&meta)?))
                        {
                            log::warn!("adblock: cache write failed: {err}");
                        }
                        (e, meta.downloaded_at)
                    })
                    .await;
                    match built {
                        Ok((engine, downloaded_at)) => {
                            this.install(engine, Some(downloaded_at));
                            Self::push_css(&app);
                        }
                        Err(e) => log::warn!("adblock: list compilation failed: {e}"),
                    }
                }
                Err(e) => log::warn!("adblock: list download failed: {e}"),
            }
            this.updating.store(false, Ordering::Relaxed);
        });
    }
}

#[cfg(windows)]
pub fn attach(webview: &tauri::Webview, state: Arc<AdblockState>) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::{WebResourceRequestedEventHandler, take_pwstr};
    use windows::core::{Interface, PWSTR, w};

    let res = webview.with_webview(move |pw| unsafe {
        let result = (|| -> windows::core::Result<()> {
            let core = pw.controller().CoreWebView2()?;
            let env = pw.environment();
            let c22 = core.cast::<ICoreWebView2_22>().ok();
            for host in HOOKED_HOSTS {
                let filter = windows::core::HSTRING::from(format!("*://*{host}/*"));
                match &c22 {
                    Some(c) => c.AddWebResourceRequestedFilterWithRequestSourceKinds(
                        &filter,
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                        COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                    )?,
                    None => core.AddWebResourceRequestedFilter(&filter, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?,
                }
            }
            let mut token = Default::default();
            core.add_WebResourceRequested(
                &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    if !state.is_enabled() {
                        return Ok(());
                    }
                    let mut ctx = COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL;
                    args.ResourceContext(&mut ctx)?;
                    let kind = match ctx {
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_DOCUMENT => return Ok(()),
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_STYLESHEET => "stylesheet",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_IMAGE => "image",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_MEDIA => "media",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FONT => "font",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_SCRIPT => "script",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_XML_HTTP_REQUEST => "xhr",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_FETCH => "xhr",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_WEBSOCKET => "websocket",
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_PING => "ping",
                        _ => "other",
                    };
                    let request = args.Request()?;
                    let mut uri = PWSTR::null();
                    request.Uri(&mut uri)?;
                    let uri = take_pwstr(uri);
                    let mut method = PWSTR::null();
                    request.Method(&mut method)?;
                    let method = take_pwstr(method);
                    if state.should_block(&uri, kind, &method) {
                        let resp = env.CreateWebResourceResponse(None, 403, w!("Blocked"), w!(""))?;
                        args.SetResponse(&resp)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            Ok(())
        })();
        if let Err(e) = result {
            log::error!("adblock: failed to hook WebView2: {e}");
        }
    });
    if let Err(e) = res {
        log::error!("adblock: with_webview failed: {e}");
    }
}

#[cfg(not(windows))]
pub fn attach(_webview: &tauri::Webview, _state: Arc<AdblockState>) {
    log::info!("adblock: network blocking is only implemented for WebView2; cosmetic filters still apply");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts() {
        assert_eq!(host_of("https://a.b.com:443/x?y"), Some("a.b.com"));
        assert!(host_matches("x.sndcdn.com", "sndcdn.com"));
        assert!(host_matches("x.SndCdn.COM.", "sndcdn.com"));
        assert!(!host_matches("evilsndcdn.com", "sndcdn.com"));
    }

    #[test]
    fn builtin_rules_are_hooked() {
        for rule in BUILTIN_RULES.lines().filter_map(|l| l.strip_prefix("||")) {
            let host = rule.split('^').next().unwrap();
            assert!(HOOKED_HOSTS.iter().any(|h| host.ends_with(h)), "{host} is not hooked");
        }
        assert!(!HOOKED_HOSTS.iter().any(|h| BUILTIN_ALLOW.iter().any(|a| a.ends_with(h) || h.ends_with(a))));
    }

    #[test]
    fn blocks_ads_but_not_player() {
        let lists = vec!["||ads.example.com^$method=post\n||sndcdn.com^".to_string()];
        let engine = AdblockState::build(lists);
        let st = AdblockState {
            filters: RwLock::new(None),
            enabled: AtomicBool::new(true),
            updating: AtomicBool::new(false),
            blocked: AtomicU64::new(0),
            dir: PathBuf::from("."),
        };
        st.install(engine, None);
        assert!(st.should_block("https://ads.example.com/a.js", "script", "POST"));
        assert!(!st.should_block("https://ads.example.com/a.js", "script", "GET"));
        assert!(st.should_block("https://deliveryengine.adswizz.com/vast", "xhr", "GET"));
        assert!(!st.should_block("https://cf-hls-media.sndcdn.com/x.m4s", "media", "GET"));
        assert!(!st.should_block("https://www.google.com/recaptcha/api.js", "script", "GET"));
        assert!(!st.should_block("https://ads.example.com/", "document", "POST"));
    }
}
