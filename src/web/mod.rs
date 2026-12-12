#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::{Control, available, open};
#[cfg(target_os = "windows")]
pub use windows::{Control, available, open};

pub enum Content {
    Page {
        url: &'static str,
        script: &'static str,
        cookie: &'static str,
        origin: &'static str,
        accept: fn(&str) -> bool,
    },
    Script {
        url: &'static str,
        script: String,
        accept: fn(&str) -> Option<String>,
        keep: bool,
    },
}

pub struct Spec {
    pub title: String,
    pub content: Content,
    pub center: (f32, f32),
    pub size: (f32, f32),
    /// Converts the logical sizes above to physical pixels; AppKit works in points.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub scale: f32,
    pub dark: bool,
    pub hidden: bool,
    /// Runs WebView2 with its low-memory flags.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub lean: bool,
    pub unavailable: &'static str,
}

pub enum Event {
    Found(String),
    Closed,
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::{Content, Event, Spec, open};
    use std::time::Duration;

    fn spec(content: Content) -> Spec {
        Spec {
            title: "probe".into(),
            content,
            center: (0., 0.),
            size: (360., 240.),
            scale: 1.,
            dark: true,
            hidden: false,
            lean: false,
            unavailable: "unavailable",
        }
    }

    fn wait(receiver: std::sync::mpsc::Receiver<Event>) -> (Option<String>, bool) {
        let mut found = None;
        loop {
            match receiver.recv_timeout(Duration::from_secs(30)) {
                Ok(Event::Found(value)) => found = Some(value),
                Ok(Event::Closed) => return (found, true),
                Err(_) => return (found, false),
            }
        }
    }

    #[test]
    #[ignore]
    fn ipc_window_reports_and_closes() {
        let (_, events) = open(spec(Content::Script {
            url: "https://example.com/",
            script: "setTimeout(()=>window.ipc.postMessage('hello'),300)".into(),
            accept: |body| (body == "hello").then(|| body.to_owned()),
            keep: false,
        }));
        assert_eq!(wait(events), (Some("hello".to_owned()), true));
    }

    #[test]
    #[ignore]
    fn cookie_window_reports_and_closes() {
        let (_, events) = open(spec(Content::Page {
            url: "https://example.com/",
            script: "document.cookie='probe=yes; path=/; secure'",
            cookie: "probe",
            origin: "https://example.com",
            accept: |value| value == "yes",
        }));
        assert_eq!(wait(events), (Some("yes".to_owned()), true));
    }
}
