//! Full-window lyrics, after Apple Music: the artwork's colors drift behind large bold lines, the
//! sung line is bright and the rest fade with distance, and the text glides up as the song moves
//! on, with lines further down arriving a little later. Clicking a line jumps there; scrolling
//! by hand pauses the follow for a few seconds.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, ScrollEvent, SharedString, div, prelude::*, px,
};

use super::Root;
use crate::lyrics::{Failure, Lyrics, Query};
use crate::theme;

/// Lines are lit this much early, as Apple Music does: reading lags hearing.
const LEAD_MS: u64 = 150;
const TOP: f32 = 76.;
const BOTTOM: f32 = 112.;
/// Where the sung line sits, as a share of the lyrics area's height.
const ANCHOR: f32 = 0.3;
const FOLLOW_AGAIN: Duration = Duration::from_millis(3500);
const SCROLL: Duration = Duration::from_millis(820);
/// Extra glide time per line below the sung one, for the wave.
const STAGGER: Duration = Duration::from_millis(55);
const CACHE: usize = 48;
/// Width of the karaoke fill's soft edge, in letters.
const FILL_EDGE: f32 = 3.;
/// Brightness of letters not sung yet: that of the next line, so the line never dims as it
/// becomes the sung one.
const UNSUNG: f32 = 0.46;
const FADE: Duration = Duration::from_millis(520);
/// How fast the clock closes a gap to the reported position.
const CATCH_UP_MS: f32 = 400.;
/// Larger gaps between the player's reported position and the running clock are real jumps.
const DRIFT_MS: f32 = 300.;
/// New lyrics fade in line by line, outward from the sung one.
const REVEAL: f32 = 520.;
const REVEAL_STEP: f32 = 40.;
const REVEAL_LINES: usize = 12;
const WIDE: f32 = 980.;
const OPEN: &str = "lyrics-open";

pub enum Fetched {
    Loading,
    Ready(Arc<Lyrics>),
    Missing,
    Failed(Option<Instant>),
}

#[derive(Default)]
pub struct View {
    heights: Rc<RefCell<Vec<f32>>>,
    manual: Option<f32>,
    wheel_at: Option<Instant>,
    track: Option<u64>,
    hero: Option<String>,
    /// Set on a new song so the text starts in place instead of sliding from the last one.
    jump: std::cell::Cell<bool>,
    /// Smooth playback clock: position in ms and when it was taken.
    clock: std::cell::Cell<Option<(f32, Instant)>>,
    /// When new lyrics were laid out, for the lines' fade-in.
    reveal: std::cell::Cell<Option<Instant>>,
}

impl Root {
    pub(super) fn toggle_lyrics(&mut self, cx: &mut Context<Self>) {
        self.lyrics_open = !self.lyrics_open;
        self.lyric_view.manual = None;
        self.lyric_view.track = None;
        self.lyric_view.clock.set(None);
        cx.notify();
    }

    /// Keeps the open view supplied: lyrics for the current track, its backdrop, and the end of
    /// a manual scroll.
    /// The line being sung, for the Discord status when that is turned on.
    pub(super) fn discord_lyric(&self) -> Option<String> {
        let discord = &self.settings.discord;
        if !discord.enabled || !discord.lyrics || !self.status.playing {
            return None;
        }
        let lyrics = self.current_lyrics()?;
        let position =
            self.status.position_ms + self.status_at.elapsed().as_millis().min(1000) as u64;
        let line = &lyrics.lines[lyrics.active(position)?];
        (!line.is_break()).then(|| line.text.clone())
    }

    pub(super) fn lyrics_tick(&mut self, cx: &mut Context<Self>) {
        // Lyrics load for the open lyrics screen, or for the Discord status.
        let discord = &self.settings.discord;
        let for_discord = discord.enabled && discord.lyrics;
        if !self.lyrics_open && !for_discord {
            return;
        }
        let Some(item) = self
            .now
            .as_ref()
            .and_then(|now| now.queue.get(now.index))
            .cloned()
        else {
            return;
        };
        if let Some(art) = item.artwork.clone()
            && self.lyrics_open
            && self.lyric_view.hero.as_ref() != Some(&art)
        {
            self.lyric_view.hero = Some(art.clone());
            self.request_hero(art, cx);
        }
        if let Some(at) = self.lyric_view.wheel_at
            && at.elapsed() > FOLLOW_AGAIN
            && self.current_lyrics().is_some_and(|l| l.synced)
        {
            self.lyric_view.manual = None;
            self.lyric_view.wheel_at = None;
        }
        let Some(track) = item.track_id else {
            return;
        };
        if self.lyrics_open && self.lyric_view.track != Some(track) {
            self.lyric_view.track = Some(track);
            self.lyric_view.manual = None;
            self.lyric_view.wheel_at = None;
            self.lyric_view.heights.borrow_mut().clear();
            self.lyric_view.jump.set(true);
        }
        let retry = match self.lyrics.get(&track) {
            None => true,
            Some(Fetched::Failed(Some(after))) => Instant::now() >= *after,
            Some(_) => false,
        };
        if !retry {
            return;
        }
        if self.lyrics.len() >= CACHE {
            self.lyrics.clear();
        }
        self.lyrics.insert(track, Fetched::Loading);
        let query = Query::new(&item.title, &item.subtitle, item.duration_ms);
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { crate::lyrics::fetch(&query) })
                .await;
            this.update(cx, |this, cx| {
                #[cfg(debug_assertions)]
                match &result {
                    Ok(found) => eprintln!(
                        "lyrics {track}: {} synced={} lines={} timed_words={}",
                        found.source,
                        found.synced,
                        found.lines.len(),
                        found.lines.iter().filter(|l| !l.words.is_empty()).count()
                    ),
                    Err(error) => eprintln!("lyrics {track}: {error:?}"),
                }
                let state = match result {
                    Ok(lyrics) => Fetched::Ready(Arc::new(lyrics)),
                    Err(Failure::Missing) => Fetched::Missing,
                    Err(Failure::Network) => Fetched::Failed(None),
                    Err(Failure::Limited(wait)) => Fetched::Failed(Some(Instant::now() + wait)),
                };
                this.lyrics.insert(track, state);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn current_lyrics(&self) -> Option<&Arc<Lyrics>> {
        match self.lyrics.get(&self.current_track()?)? {
            Fetched::Ready(lyrics) => Some(lyrics),
            _ => None,
        }
    }

    fn retry_lyrics(&mut self, cx: &mut Context<Self>) {
        if let Some(track) = self.current_track() {
            self.lyrics.remove(&track);
        }
        cx.notify();
    }

    fn seek_lyric(&mut self, at_ms: u64, cx: &mut Context<Self>) {
        let total = self.status.duration_ms;
        if total == 0 {
            return;
        }
        self.lyric_view.manual = None;
        self.lyric_view.wheel_at = None;
        self.status_at = Instant::now();
        self.seek(at_ms as f32 / total as f32, cx);
        if !self.status.playing {
            self.toggle(cx);
        }
    }

    fn wheel_lyrics(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let delta = f32::from(event.delta.pixel_delta(px(48.)).y);
        if delta == 0. {
            return;
        }
        let area = area_height(self);
        let total: f32 = self.lyric_view.heights.borrow().iter().sum();
        let current = self
            .lyric_view
            .manual
            .unwrap_or_else(|| self.fades.value_or("ly-y-0", -area * ANCHOR));
        let limit = (total - area * ANCHOR).max(0.);
        self.lyric_view.manual = Some((current - delta).clamp(-area * ANCHOR, limit));
        self.lyric_view.wheel_at = Some(Instant::now());
        cx.notify();
    }

    /// Playback position for drawing. The player reports it every 100 ms with some jitter,
    /// which would make the fill stutter; so a clock runs by itself and leans towards the
    /// reports. Only a large gap, as after a seek or a stall, moves it at once.
    fn lyric_position(&self) -> u64 {
        let clock = &self.lyric_view.clock;
        let running = self.status.playing && !self.status.buffering;
        let reported = self.status.position_ms
            + if running {
                (self.status_at.elapsed().as_millis() as u64).min(1000)
            } else {
                0
            };
        if !running {
            clock.set(None);
            return reported;
        }
        let now = Instant::now();
        let position = match clock.get() {
            Some((from, at)) => {
                let passed = now.duration_since(at).as_secs_f32() * 1000.;
                follow_clock(from, passed, reported as f32)
            }
            None => reported as f32,
        };
        clock.set(Some((position, now)));
        position as u64
    }
}

/// Where the clock is `passed` ms after `from`, given the position the player reports now.
fn follow_clock(from: f32, passed: f32, reported: f32) -> f32 {
    let gap = reported - (from + passed);
    if gap.abs() >= DRIFT_MS {
        return reported;
    }
    // Slowed down at most by half, so the fill never runs backwards.
    from + passed + (gap * (passed / CATCH_UP_MS).min(1.)).max(-passed / 2.)
}

fn area_height(root: &Root) -> f32 {
    (root.viewport_h - TOP - BOTTOM).max(120.)
}

pub fn amount(root: &Root) -> f32 {
    let target = if root.lyrics_open { 1. } else { 0. };
    root.fades
        .glide(OPEN, target, Duration::from_millis(460), target);
    root.fades.value_or(OPEN, target)
}

pub fn render(root: &Root, amount: f32, cx: &mut Context<Root>) -> Option<AnyElement> {
    let now = root.now.as_ref()?;
    let item = now.queue.get(now.index)?;
    let wide = root.viewport >= WIDE;
    let backdrop = super::pages::ambient(item.artwork.as_ref(), root, 0.);
    let state = item.track_id.and_then(|id| root.lyrics.get(&id));
    let body: AnyElement = match state {
        Some(Fetched::Ready(lyrics)) if lyrics.instrumental || lyrics.lines.is_empty() => {
            message(crate::i18n::tr("Instrumental"), None, cx)
        }
        Some(Fetched::Ready(lyrics)) => lines(root, lyrics, wide, cx),
        Some(Fetched::Missing) => message(crate::i18n::tr("No lyrics for this track"), None, cx),
        Some(Fetched::Failed(_)) => message(
            crate::i18n::tr("Couldn't load lyrics"),
            Some(crate::i18n::tr("Try again")),
            cx,
        ),
        Some(Fetched::Loading) | None => message(crate::i18n::tr("Looking for lyrics…"), None, cx),
    };
    let plain = matches!(state, Some(Fetched::Ready(l)) if !l.synced && !l.lines.is_empty());
    let source = match state {
        Some(Fetched::Ready(l)) => l.source,
        _ => "LRCLIB",
    };
    let side = wide.then(|| {
        div()
            .flex_none()
            .w(px(320.))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(20.))
            .child(
                div()
                    .size(px(300.))
                    .rounded(px(16.))
                    .shadow(vec![gpui::BoxShadow {
                        color: gpui::hsla(0., 0., 0., 0.35),
                        offset: gpui::point(px(0.), px(16.)),
                        blur_radius: px(40.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .child(root.hero_art(item.artwork.as_ref(), 300., 16.)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(22.))
                            .line_height(px(28.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme::fg())
                            .child(item.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(16.))
                            .line_height(px(22.))
                            .text_color(theme::fg_2())
                            .child(item.subtitle.clone()),
                    ),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(theme::fg_3())
                    .child(format!(
                        "{} · {source}",
                        if plain {
                            crate::i18n::tr("Unsynced lyrics")
                        } else {
                            crate::i18n::tr("Lyrics")
                        }
                    )),
            )
    });
    let close = super::player::button(
        "lyrics-close",
        "icons/close.svg",
        super::player::CONTROL,
        16.,
        None,
        &root.fades,
    )
    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.toggle_lyrics(cx)));
    Some(
        div()
            .id("lyrics")
            .occlude()
            .absolute()
            .inset_0()
            .opacity(amount)
            .bg(theme::bg())
            .children(backdrop)
            .child(div().absolute().inset_0().bg(theme::shade(0.25)))
            .child(
                div()
                    .absolute()
                    .top(px(TOP))
                    .bottom(px(BOTTOM))
                    .left_0()
                    .right_0()
                    .px(px(if wide { 72. } else { 32. }))
                    .flex()
                    .gap(px(64.))
                    .children(side)
                    .child(body),
            )
            .child(
                div()
                    .absolute()
                    .top(px(TOP - 8.))
                    .right(px(24.))
                    .child(close),
            )
            .into_any_element(),
    )
}

fn message(text: &'static str, action: Option<&'static str>, cx: &mut Context<Root>) -> AnyElement {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(16.))
        .child(
            div()
                .text_size(px(24.))
                .line_height(px(30.))
                .font_weight(FontWeight::BOLD)
                .text_color(theme::fg_2())
                .child(text),
        )
        .children(action.map(|label| {
            div()
                .id("lyrics-retry")
                .rounded_full()
                .bg(theme::glass())
                .px(px(16.))
                .py(px(8.))
                .cursor_pointer()
                .child(label)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.retry_lyrics(cx)))
        }))
        .into_any_element()
}

fn lines(root: &Root, lyrics: &Arc<Lyrics>, wide: bool, cx: &mut Context<Root>) -> AnyElement {
    let fades = &root.fades;
    let area = area_height(root);
    // The line changes a little early, as reading lags hearing; the fill follows the audio.
    let heard = root.lyric_position();
    let position = heard + LEAD_MS;
    let active = lyrics.active(position);
    let heights = root.lyric_view.heights.borrow().clone();
    let height = |i: usize| heights.get(i).copied().unwrap_or(56.);
    let top_of = |i: usize| (0..i).map(height).sum::<f32>();
    let manual = root.lyric_view.manual;
    let follow = match (manual, active) {
        (Some(offset), _) => offset,
        (None, _) if !lyrics.synced => -24.,
        (None, Some(i)) => top_of(i) - area * ANCHOR,
        (None, None) => -area * ANCHOR,
    };
    // New lyrics are placed without sliding, and stay hidden until their real heights are
    // known, so they do not jump into place; then they fade in.
    let placing = root.lyric_view.jump.get();
    if placing {
        for i in 0..lyrics.lines.len() {
            fades.jump(format!("ly-y-{i}"), follow);
        }
        if heights.len() == lyrics.lines.len() {
            root.lyric_view.jump.set(false);
            root.lyric_view.reveal.set(Some(Instant::now()));
        }
        root.karaoke_live.set(true);
    }
    let revealing = root
        .lyric_view
        .reveal
        .get()
        .map(|at| at.elapsed().as_secs_f32() * 1000.)
        .filter(|ms| *ms < REVEAL + REVEAL_STEP * REVEAL_LINES as f32);
    if revealing.is_some() {
        root.karaoke_live.set(true);
    } else {
        root.lyric_view.reveal.set(None);
    }
    let origin = active.unwrap_or(0);
    let size = if wide { 34. } else { 28. };
    let t = root.epoch.elapsed().as_secs_f32();
    if lyrics.synced && root.status.playing {
        // Keeps frames coming between status polls while text moves or dots pulse.
        root.ambient_live.set(true);
    }
    let mut column = Vec::with_capacity(lyrics.lines.len());
    for (i, line) in lyrics.lines.iter().enumerate() {
        let lead = active.map_or(0, |a| i.saturating_sub(a).min(8)) as u32;
        let y_key = format!("ly-y-{i}");
        let glide = if manual.is_some() {
            Duration::from_millis(140)
        } else {
            SCROLL + STAGGER * lead
        };
        fades.glide(y_key.clone(), follow, glide, follow);
        let shift = fades.value_or(&y_key, follow);
        let sung = active == Some(i);
        let distance = active.map_or(i + 1, |a| a.abs_diff(i)) as f32;
        let target = if !lyrics.synced {
            0.9
        } else if sung {
            1.
        } else if manual.is_some() {
            0.55
        } else if active.is_some_and(|a| i < a) {
            0.3
        } else {
            (UNSUNG - 0.05 * (distance - 1.)).max(0.16)
        };
        let o_key = format!("ly-o-{i}");
        if placing {
            fades.jump(o_key.clone(), target);
        }
        fades.glide(o_key.clone(), target, FADE, target);
        let shown = if placing {
            0.
        } else if let Some(ms) = revealing {
            let step = i.abs_diff(origin).min(REVEAL_LINES) as f32;
            let x = ((ms - step * REVEAL_STEP) / REVEAL).clamp(0., 1.);
            1. - (1. - x).powi(3)
        } else {
            1.
        };
        let opacity = fades.value_or(&o_key, target) * shown;
        let row = if line.is_break() {
            dots(root, lyrics, i, sung, position, t)
        } else {
            let id = SharedString::from(format!("ly-{i}"));
            let start = line.start_ms;
            div()
                .id(id.clone())
                .px(px(14.))
                .py(px(size * 0.32))
                .rounded(px(14.))
                .text_size(px(size))
                .line_height(px(size * 1.2))
                .font_weight(FontWeight::BOLD)
                .text_color(theme::fg())
                .opacity(opacity)
                .map(|el| {
                    if line.words.is_empty() {
                        el.child(line.text.clone())
                    } else {
                        if sung && root.status.playing {
                            root.karaoke_live.set(true);
                        }
                        el.child(karaoke(line, sung.then_some(heard), size))
                    }
                })
                .when(lyrics.synced, |el| {
                    // A hover style is checked against the pointer every frame; hover events
                    // only come when the mouse moves, so they stick while the text scrolls.
                    el.cursor_pointer()
                        .hover(|style| style.bg(theme::glass()))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.seek_lyric(start, cx)
                        }))
                })
                .into_any_element()
        };
        column.push(div().relative().top(px(-shift)).child(row));
    }
    let store = root.lyric_view.heights.clone();
    let entity = cx.entity_id();
    div()
        .id("lyrics-area")
        .relative()
        .flex_1()
        .min_w_0()
        .max_w(px(820.))
        .h_full()
        .overflow_hidden()
        .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| this.wheel_lyrics(event, cx)))
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .flex()
                .flex_col()
                .on_children_prepainted(move |bounds, _, cx| {
                    let measured: Vec<f32> =
                        bounds.iter().map(|b| f32::from(b.size.height)).collect();
                    let mut old = store.borrow_mut();
                    let changed = old.len() != measured.len()
                        || old.iter().zip(&measured).any(|(a, b)| (a - b).abs() > 0.5);
                    if changed {
                        *old = measured;
                        cx.notify(entity);
                    }
                })
                .children(column),
        )
        .into_any_element()
}

/// A line timed word by word. While it is sung, a soft edge sweeps across each word over its
/// own duration, as in Apple Music; otherwise it is plain text laid out the same way, so the
/// line does not reflow when it becomes the sung one.
fn karaoke(line: &crate::lyrics::Line, position: Option<u64>, size: f32) -> AnyElement {
    let space = size * 0.27;
    let words = line.words.iter().filter_map(|word| {
        let slice = line.text.get(word.range.clone())?;
        let text = slice.trim_end();
        if text.is_empty() {
            return None;
        }
        // A space after the word, inside its range or given as a word of its own.
        let gap = text.len() < slice.len()
            || line.text[word.range.end..].starts_with(char::is_whitespace);
        let mut el = div();
        if gap {
            el = el.mr(px(space));
        }
        let Some(at) = position else {
            return Some(el.child(text.to_owned()));
        };
        let span = word.end_ms.saturating_sub(word.start_ms).max(1) as f32;
        let progress = (at.saturating_sub(word.start_ms) as f32 / span).clamp(0., 1.);
        let progress = if at < word.start_ms { 0. } else { progress };
        let count = text.chars().count().max(1) as f32;
        // The lit edge is a soft ramp a few letters wide that sweeps across the word, so the
        // fill reads as one gradient moving rather than letters switching on.
        let front = progress * (count + FILL_EDGE);
        let highlights: Vec<_> = text
            .char_indices()
            .enumerate()
            .map(|(k, (at, c))| {
                let x = ((front - k as f32) / FILL_EDGE).clamp(0., 1.);
                let lit = x * x * (3. - 2. * x);
                // gpui blends a highlight color over the text color, which keeps the
                // text's alpha; fading is the only way to dim single letters.
                (
                    at..at + c.len_utf8(),
                    gpui::HighlightStyle {
                        fade_out: Some((1. - UNSUNG) * (1. - lit)),
                        ..Default::default()
                    },
                )
            })
            .collect();
        Some(el.child(
            gpui::StyledText::new(SharedString::from(text.to_owned())).with_highlights(highlights),
        ))
    });
    div().flex().flex_wrap().children(words).into_any_element()
}

/// Three dots that fill over an instrumental break and collapse when the singing resumes.
fn dots(root: &Root, lyrics: &Lyrics, i: usize, sung: bool, position: u64, t: f32) -> AnyElement {
    let key = format!("ly-b-{i}");
    let target = if sung { 1. } else { 0. };
    root.fades
        .glide(key.clone(), target, Duration::from_millis(420), target);
    let shown = root.fades.value_or(&key, target);
    let start = lyrics.lines[i].start_ms;
    let end = lyrics.next_start(i).unwrap_or(start + 1);
    let progress = if sung {
        (position.saturating_sub(start) as f32 / end.saturating_sub(start).max(1) as f32).min(1.)
    } else {
        0.
    };
    let pulse = 1. + 0.12 * (t * 2.6).sin() * shown;
    let dot = |k: usize| {
        let lit = (progress * 3. - k as f32).clamp(0., 1.);
        let side = 11. * pulse * shown;
        div()
            .size(px(side))
            .rounded_full()
            .bg(theme::fg())
            .opacity(0.3 + 0.7 * lit)
    };
    div()
        .h(px(56. * shown))
        .px(px(16.))
        .flex()
        .items_center()
        .gap(px(9. * shown))
        .opacity(shown)
        .child(dot(0))
        .child(dot(1))
        .child(dot(2))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs the clock for `seconds` against a player that reports every 100 ms, up to 50 ms
    /// late, and returns the final error and whether the clock ever went back.
    fn run(start_error: f32, seconds: f32) -> (f32, bool) {
        const FRAME: f32 = 16.;
        let mut heard = 60_000.;
        let mut clock = heard + start_error;
        let (mut report, mut report_at, mut reports) = (heard, heard, 0);
        let mut back = false;
        for _ in 0..(seconds * 1000. / FRAME) as usize {
            heard += FRAME;
            if heard - report_at >= 100. {
                reports += 1;
                report_at = heard;
                report = heard - [0., 50., 20., 35.][reports % 4];
            }
            let next = follow_clock(clock, FRAME, report + heard - report_at);
            back |= next < clock;
            clock = next;
        }
        (clock - heard, back)
    }

    #[test]
    fn a_clock_that_starts_off_catches_up_smoothly() {
        for error in [-290., -150., 0., 150., 290.] {
            let (left, back) = run(error, 3.);
            assert!(left.abs() < 50., "{error} -> {left}");
            assert!(!back);
        }
    }

    #[test]
    fn a_seek_moves_the_clock_at_once() {
        assert_eq!(follow_clock(1_000., 16., 90_000.), 90_000.);
        assert_eq!(follow_clock(90_000., 16., 1_000.), 1_000.);
    }
}
