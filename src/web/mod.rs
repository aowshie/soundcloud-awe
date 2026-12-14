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
        /// Read together with `cookie`, reported as `"{cookie}\n{extra}"` when present.
        extra: Option<&'static str>,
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

#[derive(Clone, Copy)]
pub(crate) struct Watch {
    pub origin: &'static str,
    pub name: &'static str,
    pub extra: Option<&'static str>,
    pub accept: fn(&str) -> bool,
}

/// Polls to wait for `extra` once the main cookie is set: both come from one response,
/// but the store may expose them a moment apart.
const EXTRA_POLLS: u8 = 10;

impl Watch {
    /// The value to report from one look at the cookie store, if it is ready.
    pub(crate) fn pick(
        &self,
        cookies: impl Iterator<Item = (String, String)> + Clone,
        waited: &std::cell::Cell<u8>,
    ) -> Option<String> {
        let find = |name: &str| {
            cookies
                .clone()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value)
                .filter(|value| (self.accept)(value))
        };
        let main = find(self.name)?;
        let Some(extra) = self.extra else {
            return Some(main);
        };
        match find(extra) {
            Some(extra) => Some(format!("{main}\n{extra}")),
            None if waited.get() < EXTRA_POLLS => {
                waited.set(waited.get() + 1);
                None
            }
            None => Some(main),
        }
    }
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
            extra: None,
            origin: "https://example.com",
            accept: |value| value == "yes",
        }));
        assert_eq!(wait(events), (Some("yes".to_owned()), true));
    }
}

#[cfg(test)]
mod watch_tests {
    use super::Watch;
    use std::cell::Cell;

    #[test]
    fn waits_briefly_for_the_extra_cookie() {
        let watch = Watch {
            origin: "https://example.com",
            name: "a",
            extra: Some("b"),
            accept: |value| !value.contains(' '),
        };
        let jar = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect::<Vec<_>>()
        };
        let waited = Cell::new(0);
        assert_eq!(watch.pick(jar(&[("b", "2")]).into_iter(), &waited), None);
        assert_eq!(watch.pick(jar(&[("a", "1")]).into_iter(), &waited), None);
        assert_eq!(
            watch.pick(jar(&[("a", "1"), ("b", "2")]).into_iter(), &waited),
            Some("1\n2".into())
        );
        assert_eq!(
            watch.pick(jar(&[("a", "1"), ("b", "bad value")]).into_iter(), &waited),
            None
        );
        let waited = Cell::new(0);
        let found = (0..20).find_map(|_| watch.pick(jar(&[("a", "1")]).into_iter(), &waited));
        assert_eq!(
            found,
            Some("1".into()),
            "gives up on extra and keeps the sign-in"
        );
    }
}
