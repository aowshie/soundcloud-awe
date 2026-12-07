use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::audio::Status;
use crate::web::{self, Content, Control, Event, Spec};

const PAGE: &str = "https://soundcloud.com/robots.txt";
const SCRIPT: &str = r##"(()=>{if(location.origin!=="https://soundcloud.com"||window.top!==window||window.__scw)return;window.__scw={};const S=__STATE__;const send=m=>window.ipc.postMessage(m);const opts={auto_play:false,buying:false,sharing:false,download:false,show_artwork:false,show_comments:false,visual:false};const track=t=>"https://api.soundcloud.com/tracks/"+t;const go=()=>{document.documentElement.style.background="#000";document.body.replaceChildren();const f=document.createElement("iframe");f.allow="autoplay; encrypted-media";f.style.cssText="width:100%;height:166px;border:0";f.src="https://w.soundcloud.com/player/?url="+encodeURIComponent(track(S.track))+"&"+Object.entries(opts).map(([k,v])=>k+"="+v).join("&");document.body.appendChild(f);const s=document.createElement("script");s.src="https://w.soundcloud.com/player/api.js";s.onerror=()=>send("e");s.onload=()=>{const w=SC.Widget(f);const E=SC.Widget.Events;let dur=0,pos=S.position,seek=S.position,vol=S.volume,playing=false,ended=false,pending=true,started=false,want=true,last=0;const report=force=>{if(!started&&!ended)return;const now=Date.now();if(!force&&now-last<200)return;last=now;send("s:"+Math.max(0,Math.round(pos))+":"+(playing?1:0)+":"+(ended?1:0)+":"+Math.max(0,Math.round(dur)))};const ready=()=>{if(!pending)return;pending=false;w.setVolume(vol*100);w.getDuration(d=>{dur=d||0;report(true)});if(seek>0)w.seekTo(seek);seek=0;if(want)w.play()};w.bind(E.READY,ready);w.bind(E.PLAY_PROGRESS,e=>{pos=e.currentPosition;report(false)});w.bind(E.PLAY,()=>{started=true;playing=true;ended=false;report(true)});w.bind(E.PAUSE,()=>{playing=false;report(true)});w.bind(E.FINISH,()=>{playing=false;ended=true;pos=dur||pos;report(true)});w.bind(E.ERROR,()=>send("e"));window.__scw={play:()=>{want=true;ended=false;w.play()},pause:()=>{want=false;w.pause()},seek:ms=>{pos=ms;w.seekTo(ms);if(ended){ended=false;w.play()}report(true)},volume:v=>{vol=v;w.setVolume(v*100)},load:(t,ms)=>{pending=true;want=true;started=false;seek=ms;pos=ms;dur=0;playing=false;ended=false;report(true);w.load(track(t),Object.assign({callback:ready},opts))}};send("ready")};document.head.appendChild(s)};if(document.body)go();else addEventListener("DOMContentLoaded",go)})()"##;

pub struct Widget {
    control: Control,
    ready: Arc<AtomicBool>,
    stale: Arc<AtomicBool>,
    status: Arc<Mutex<Status>>,
}

fn accept(body: &str) -> Option<String> {
    let valid = body == "ready"
        || body == "e"
        || body.strip_prefix("s:").is_some_and(|rest| {
            rest.len() <= 64
                && rest.split(':').count() == 4
                && rest.bytes().all(|b| b.is_ascii_digit() || b == b':')
        });
    valid.then(|| body.to_owned())
}

fn apply(status: &Mutex<Status>, message: &str) {
    let Ok(mut status) = status.lock() else {
        return;
    };
    if message == "e" {
        status.failed = true;
        status.playing = false;
        return;
    }
    let Some(rest) = message.strip_prefix("s:") else {
        return;
    };
    let parts: Vec<u64> = rest
        .split(':')
        .filter_map(|part| part.parse().ok())
        .collect();
    let [position, playing, ended, duration] = parts[..] else {
        return;
    };
    status.loaded = true;
    status.buffering = false;
    status.position_ms = position;
    status.playing = playing == 1;
    status.ended = ended == 1;
    if duration > 0 {
        status.duration_ms = duration;
    }
}

fn state(track: u64, position_ms: u64, volume: f32) -> String {
    format!(
        "{{\"track\":{track},\"position\":{position_ms},\"volume\":{}}}",
        volume.clamp(0., 1.)
    )
}

impl Widget {
    pub fn open(track: u64, position_ms: u64, volume: f32) -> Self {
        let spec = Spec {
            title: "SoundCloud".into(),
            content: Content::Script {
                url: PAGE,
                script: SCRIPT.replace("__STATE__", &state(track, position_ms, volume)),
                accept,
                keep: true,
            },
            center: (0., 0.),
            size: (480., 240.),
            scale: 1.,
            dark: true,
            hidden: true,
            lean: true,
            unavailable: "WebView2 is unavailable",
        };
        let (control, events) = web::open(spec);
        let ready = Arc::new(AtomicBool::new(false));
        let stale = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new(Status {
            buffering: true,
            position_ms,
            ..Status::default()
        }));
        let shared = (ready.clone(), stale.clone(), status.clone());
        let _ = std::thread::Builder::new()
            .name("widget".into())
            .spawn(move || {
                let (ready, stale, status) = shared;
                for event in events {
                    match event {
                        Event::Found(message) if message == "ready" => {
                            ready.store(true, Ordering::SeqCst)
                        }
                        Event::Found(message) if !stale.load(Ordering::SeqCst) => {
                            apply(&status, &message)
                        }
                        Event::Found(_) => {}
                        Event::Closed => {
                            ready.store(false, Ordering::SeqCst);
                            if let Ok(mut status) = status.lock()
                                && !status.ended
                            {
                                status.failed = true;
                                status.playing = false;
                            }
                            break;
                        }
                    }
                }
            });
        Self {
            control,
            ready,
            stale,
            status,
        }
    }

    pub fn load(&self, track: u64, position_ms: u64) -> bool {
        if !self.ready.load(Ordering::SeqCst) {
            return false;
        }
        if let Ok(mut status) = self.status.lock() {
            *status = Status {
                buffering: true,
                position_ms,
                ..Status::default()
            };
        }
        self.stale.store(false, Ordering::SeqCst);
        self.run(format!("__scw.load({track},{position_ms})"));
        true
    }

    pub fn play(&self) {
        self.mark(true);
        self.run("__scw.play()".into());
    }

    pub fn pause(&self) {
        self.mark(false);
        self.run("__scw.pause()".into());
    }

    pub fn seek(&self, position_ms: u64) {
        if let Ok(mut status) = self.status.lock() {
            status.position_ms = position_ms;
            if status.ended {
                status.ended = false;
                status.playing = true;
            }
        }
        self.run(format!("__scw.seek({position_ms})"));
    }

    pub fn volume(&self, volume: f32) {
        self.run(format!("__scw.volume({})", volume.clamp(0., 1.)));
    }

    pub fn ready(&self) -> bool {
        self.ready.load(Ordering::SeqCst)
    }

    pub fn stop(&self) {
        self.stale.store(true, Ordering::SeqCst);
        if let Ok(mut status) = self.status.lock() {
            *status = Status::default();
        }
        self.run("__scw.pause()".into());
    }

    pub fn status(&self) -> Status {
        self.status.lock().map(|status| *status).unwrap_or_default()
    }

    fn mark(&self, playing: bool) {
        if let Ok(mut status) = self.status.lock()
            && status.loaded
            && !status.failed
        {
            status.playing = playing;
        }
    }

    fn run(&self, call: String) {
        self.control
            .eval(format!("window.__scw&&window.__scw.load&&{call}"));
    }
}

impl Drop for Widget {
    fn drop(&mut self) {
        self.control.close();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    const PROTECTED: u64 = 2362476668;

    fn line(widget: &super::Widget, label: &str) -> crate::audio::Status {
        let status = widget.status();
        println!(
            "{label}: loaded={} playing={} ended={} failed={} pos={} dur={}",
            status.loaded,
            status.playing,
            status.ended,
            status.failed,
            status.position_ms,
            status.duration_ms
        );
        status
    }

    #[test]
    #[ignore]
    fn protected_track_plays_through_widget() {
        let widget = super::Widget::open(PROTECTED, 0, 0.05);
        std::thread::sleep(Duration::from_secs(12));
        let first = line(&widget, "start");
        assert!(first.loaded && first.playing && first.position_ms > 1000);
        widget.seek(60_000);
        std::thread::sleep(Duration::from_secs(3));
        let seeked = line(&widget, "seek");
        assert!(seeked.position_ms >= 60_000);
        widget.pause();
        std::thread::sleep(Duration::from_secs(2));
        let paused = line(&widget, "pause");
        std::thread::sleep(Duration::from_secs(2));
        let still = line(&widget, "still");
        assert!(!still.playing && still.position_ms == paused.position_ms);
        widget.play();
        std::thread::sleep(Duration::from_secs(3));
        assert!(line(&widget, "resume").playing);
        widget.stop();
        assert!(widget.load(PROTECTED, 100_000));
        std::thread::sleep(Duration::from_secs(14));
        let ended = line(&widget, "reload");
        assert!(ended.ended || ended.position_ms > 100_000);
    }
}
