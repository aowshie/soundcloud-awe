//! The proxy from the system settings, the one browsers use.

/// `server` and `bypass` as Windows stores them.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub struct System {
    pub server: String,
    pub bypass: String,
}

impl System {
    /// The proxy for https requests: `host:port` for everything, or `https=host:port;socks=…`.
    pub fn proxy(&self) -> Option<ureq::Proxy> {
        let entries = || {
            self.server
                .split([';', ' '])
                .map(str::trim)
                .filter(|entry| !entry.is_empty())
        };
        let named = |name: &str| {
            entries().find_map(|entry| {
                let (key, value) = entry.split_once('=')?;
                key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
            })
        };
        let (scheme, address) = named("https")
            .or_else(|| entries().find(|entry| !entry.contains('=')))
            .map(|address| ("http", address))
            .or_else(|| named("socks").map(|address| ("socks5", address)))?;
        let (scheme, address) = address.split_once("://").unwrap_or((scheme, address));
        let uri: ureq::http::Uri = format!("{scheme}://{}", address.trim_end_matches('/'))
            .parse()
            .ok()?;
        let protocol = match scheme.to_ascii_lowercase().as_str() {
            "http" => ureq::ProxyProtocol::Http,
            "https" => ureq::ProxyProtocol::Https,
            // The proxy resolves the names, as in browsers: local DNS may be blocked or forged.
            "socks" | "socks5" | "socks5h" => ureq::ProxyProtocol::Socks5h,
            "socks4" => ureq::ProxyProtocol::Socks4,
            _ => return None,
        };
        let mut proxy = ureq::Proxy::builder(protocol).host(uri.host()?);
        if let Some(port) = uri.port_u16() {
            proxy = proxy.port(port);
        }
        for host in self.bypass.split([';', ' ']).map(str::trim) {
            // `<local>` stands for names without a dot, which the app never asks for.
            if !host.is_empty() && !host.starts_with('<') {
                proxy = proxy.no_proxy(host);
            }
        }
        proxy.build().ok()
    }
}

#[cfg(target_os = "windows")]
pub fn system() -> Option<System> {
    use windows::Win32::Foundation::{GlobalFree, HGLOBAL};
    use windows::Win32::Networking::WinHttp::{
        WINHTTP_CURRENT_USER_IE_PROXY_CONFIG, WinHttpGetIEProxyConfigForCurrentUser,
    };
    use windows::core::PWSTR;

    fn take(text: PWSTR) -> String {
        if text.is_null() {
            return String::new();
        }
        unsafe {
            let copy = text.to_string().unwrap_or_default();
            let _ = GlobalFree(Some(HGLOBAL(text.0 as _)));
            copy
        }
    }

    let mut config = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
    unsafe { WinHttpGetIEProxyConfigForCurrentUser(&mut config) }.ok()?;
    take(config.lpszAutoConfigUrl);
    let system = System {
        server: take(config.lpszProxy),
        bypass: take(config.lpszProxyBypass),
    };
    (!system.server.is_empty()).then_some(system)
}

#[cfg(not(target_os = "windows"))]
pub fn system() -> Option<System> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use ureq::ProxyProtocol::{Http, Socks5h};

    fn parse(server: &str) -> Option<(ureq::ProxyProtocol, String, u16)> {
        let system = System {
            server: server.into(),
            bypass: String::new(),
        };
        let proxy = system.proxy()?;
        Some((proxy.protocol(), proxy.host().to_owned(), proxy.port()))
    }

    #[test]
    fn reads_every_form_windows_stores() {
        let local = |protocol, port| Some((protocol, "127.0.0.1".to_owned(), port));
        assert_eq!(parse("127.0.0.1:7890"), local(Http, 7890));
        assert_eq!(parse("http://127.0.0.1:7890/"), local(Http, 7890));
        assert_eq!(
            parse("http=127.0.0.1:1;https=127.0.0.1:2;socks=127.0.0.1:3"),
            local(Http, 2)
        );
        assert_eq!(parse("socks=127.0.0.1:10808"), local(Socks5h, 10808));
        assert_eq!(parse("socks5://127.0.0.1:1080"), local(Socks5h, 1080));
        // Windows sends only plain http through this one.
        assert_eq!(parse("http=127.0.0.1:1"), None);
        assert_eq!(parse(""), None);
    }

    #[test]
    fn bypassed_hosts_go_direct() {
        let proxy = System {
            server: "127.0.0.1:7890".into(),
            bypass: "localhost;*.sndcdn.com;<local>".into(),
        }
        .proxy()
        .unwrap();
        assert!(proxy.is_no_proxy(&"https://i1.sndcdn.com/a.jpg".parse().unwrap()));
        assert!(!proxy.is_no_proxy(&"https://api-v2.soundcloud.com/".parse().unwrap()));
    }
}
