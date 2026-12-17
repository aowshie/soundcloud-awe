//! The equalizer panel: a switch, the curve with a handle per band, and presets.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, Bounds, ClickEvent, Context, FontWeight, MouseButton, MouseDownEvent, PathBuilder,
    Pixels, Point, SharedString, Window, canvas, div, point, prelude::*, px,
};

use super::Root;
use crate::eq::{BANDS, FREQUENCIES, MAX_DB, PRESETS};
use crate::theme;

const WIDTH: f32 = 372.;
const PAD: f32 = 20.;
const GRAPH_H: f32 = 156.;
/// Room above and below the curve for the handles.
const INSET: f32 = 12.;
const KNOB: f32 = 16.;
const LOW: f32 = 30.;
const HIGH: f32 = 20000.;
const STEP: f32 = 0.5;
const SHOW: Duration = Duration::from_millis(220);
const HIDE: Duration = Duration::from_millis(150);
const CURVE: Duration = Duration::from_millis(320);
const DRIFT: f32 = 6.;
const OPEN: &str = "eq-open";
const ON: &str = "eq-on";

#[derive(Default)]
pub struct View {
    pub open: bool,
    drag: Option<usize>,
    graph: Rc<Cell<Bounds<Pixels>>>,
    pub button: Rc<Cell<Bounds<Pixels>>>,
}

fn x_of(frequency: f32, width: f32) -> f32 {
    (frequency / LOW).ln() / (HIGH / LOW).ln() * width
}

fn y_of(db: f32, height: f32) -> f32 {
    let usable = height - 2. * INSET;
    INSET + (1. - (db + MAX_DB) / (2. * MAX_DB)) * usable
}

fn db_of(y: f32, height: f32) -> f32 {
    let usable = height - 2. * INSET;
    let db = (1. - (y - INSET) / usable) * 2. * MAX_DB - MAX_DB;
    let db = (db / STEP).round() * STEP;
    // A little pull toward flat, so a band is easy to reset.
    if db.abs() < 0.75 {
        0.
    } else {
        db.clamp(-MAX_DB, MAX_DB)
    }
}

fn label(frequency: f32) -> String {
    if frequency >= 1000. {
        let k = frequency / 1000.;
        if k.fract() == 0. {
            format!("{k}k")
        } else {
            format!("{k:.1}k")
        }
    } else {
        format!("{frequency}")
    }
}

fn db_text(db: f32) -> String {
    if db == 0. {
        "0 dB".into()
    } else {
        format!("{db:+.1} dB")
    }
}

impl Root {
    pub(super) fn toggle_equalizer(&mut self, cx: &mut Context<Self>) {
        self.eq_view.open = !self.eq_view.open;
        cx.notify();
    }

    fn close_equalizer(&mut self, cx: &mut Context<Self>) {
        if self.eq_view.open && self.eq_view.drag.is_none() {
            self.eq_view.open = false;
            cx.notify();
        }
    }

    fn pick_preset(&mut self, name: &'static str, cx: &mut Context<Self>) {
        let Some(preset) = crate::eq::preset(name) else {
            return;
        };
        let eq = &mut self.settings.equalizer;
        eq.preset = name.into();
        eq.effect = name.into();
        eq.gains = preset.gains;
        eq.on = true;
        self.save_settings(cx);
    }

    /// `clicks` is the press's click count when starting, 0 while moving.
    fn drag_band(&mut self, at: Point<Pixels>, clicks: usize, cx: &mut Context<Self>) {
        let start = clicks > 0;
        let graph = self.eq_view.graph.get();
        let width = f32::from(graph.size.width).max(1.);
        let local = at - graph.origin;
        if start {
            let x = f32::from(local.x);
            let nearest = (0..BANDS).min_by(|a, b| {
                let da = (x_of(FREQUENCIES[*a], width) - x).abs();
                let db = (x_of(FREQUENCIES[*b], width) - x).abs();
                da.total_cmp(&db)
            });
            self.eq_view.drag = nearest;
            // Repaint even if the value stays, so the drag listeners get added.
            cx.notify();
        }
        let Some(band) = self.eq_view.drag else {
            return;
        };
        // A double click puts the band back to flat.
        let db = if clicks >= 2 {
            0.
        } else {
            db_of(f32::from(local.y), f32::from(graph.size.height))
        };
        let eq = &mut self.settings.equalizer;
        if eq.gains[band] == db && eq.on {
            return;
        }
        eq.gains[band] = db;
        eq.on = true;
        // Named again on release, if it lands on a preset: renaming mid-drag reflowed the panel.
        eq.preset.clear();
        crate::eq::set(eq.active());
        cx.notify();
    }

    fn release_band(&mut self, cx: &mut Context<Self>) {
        if self.eq_view.drag.take().is_some() {
            let eq = &mut self.settings.equalizer;
            eq.preset = crate::eq::matching(&eq.gains, &eq.character())
                .map(|preset| preset.name.to_owned())
                .unwrap_or_default();
            self.save_settings(cx);
        }
    }
}

pub fn button_icon(root: &Root) -> Option<gpui::Rgba> {
    (root.eq_view.open || root.settings.equalizer.on).then(theme::accent)
}

pub fn render(root: &Root, cx: &mut Context<Root>) -> Option<AnyElement> {
    let open = root.eq_view.open;
    root.fades.glide(
        OPEN,
        if open { 1. } else { 0. },
        if open { SHOW } else { HIDE },
        0.,
    );
    let shown = root.fades.value_or(OPEN, 0.);
    if !open && shown <= 0.01 {
        return None;
    }
    let eased = 1. - (1. - shown).powi(3);
    let eq = &root.settings.equalizer;
    let on = if eq.on { 1. } else { 0. };
    root.fades.glide(ON, on, Duration::from_millis(260), on);
    let lit = root.fades.value_or(ON, on);
    let dragging = root.eq_view.drag;
    let gains: [f32; BANDS] = std::array::from_fn(|band| {
        let key = format!("eq-band-{band}");
        if dragging.is_some() {
            root.fades.jump(key.clone(), eq.gains[band]);
        } else {
            root.fades
                .glide(key.clone(), eq.gains[band], CURVE, eq.gains[band]);
        }
        root.fades.value_or(&key, eq.gains[band])
    });

    let button = root.eq_view.button.get();
    let corner = point(
        button.right(),
        button.top() - px(12. - DRIFT * (1. - eased)),
    );

    let subtitle = match dragging {
        Some(band) => format!(
            "{} Hz · {}",
            label(FREQUENCIES[band]),
            db_text(eq.gains[band])
        ),
        None if !eq.on => crate::i18n::tr("Off").to_owned(),
        None if eq.preset.is_empty() => match crate::eq::preset(&eq.effect).filter(|p| p.fun) {
            Some(fun) => format!(
                "{} · {}",
                crate::i18n::tr("Custom"),
                crate::i18n::tr(fun.name)
            ),
            None => crate::i18n::tr("Custom").to_owned(),
        },
        None => crate::eq::preset(&eq.preset)
            .map_or(crate::i18n::tr("Custom"), |preset| {
                crate::i18n::tr(preset.name)
            })
            .to_owned(),
    };

    let header = div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(17.))
                        .line_height(px(22.))
                        .font_weight(FontWeight::BOLD)
                        .child(crate::i18n::tr("Equalizer")),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(theme::fg_2())
                        .truncate()
                        .child(subtitle),
                ),
        )
        .child(super::settings::toggle(
            "eq-switch",
            eq.on,
            root,
            cx,
            |settings, on| settings.equalizer.on = on,
        ));

    let store = root.eq_view.graph.clone();
    let character = eq.character();
    let accent = theme::accent();
    let line = theme::stroke();
    let knob_color = gpui::rgb(0xffffff);
    let entity = cx.weak_entity();
    let held = dragging.is_some();
    let graph = canvas(
        move |bounds, _, _| store.set(bounds),
        move |bounds, _, window, _| {
            paint_graph(
                bounds, &gains, &character, lit, accent, line, knob_color, window,
            );
            // Mouse listeners last one frame, so they are added again on every paint
            // while a band is held, as the other sliders do.
            if held {
                super::slider::follow(
                    window,
                    entity.clone(),
                    |this, at, cx| this.drag_band(at, 0, cx),
                    |this, cx| this.release_band(cx),
                );
            }
        },
    )
    .size_full();
    let graph = div()
        .id("eq-graph")
        .relative()
        .w_full()
        .h(px(GRAPH_H))
        .cursor(gpui::CursorStyle::ResizeUpDown)
        .child(graph)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.drag_band(event.position, event.click_count.max(1), cx);
            }),
        );

    let inner = WIDTH - 2. * PAD;
    let labels = div()
        .relative()
        .w_full()
        .h(px(16.))
        .children(FREQUENCIES.iter().enumerate().map(|(band, frequency)| {
            let x = x_of(*frequency, inner);
            let active = dragging == Some(band);
            div()
                .absolute()
                .top_0()
                .left(px(x - 20.))
                .w(px(40.))
                .flex()
                .justify_center()
                .text_size(px(11.))
                .text_color(if active { theme::fg() } else { theme::fg_3() })
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .child(label(*frequency))
        }));

    // The set of chips never changes, so the panel keeps its size whatever is picked.
    let group = |fun: bool, cx: &mut Context<Root>| {
        div().flex().flex_wrap().gap(px(8.)).children(
            PRESETS
                .iter()
                .filter(|preset| preset.fun == fun)
                .map(|preset| {
                    let active = eq.on && eq.preset == preset.name;
                    chip(preset.name, active, Some(preset.name), root, cx)
                }),
        )
    };
    let chips = div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(group(false, cx))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::fg_3())
                .child("lol"),
        )
        .child(group(true, cx));

    Some(
        gpui::deferred(
            gpui::anchored()
                .position(corner)
                .anchor(gpui::Anchor::BottomRight)
                .snap_to_window_with_margin(px(12.))
                .child(
                    div()
                        .id("equalizer")
                        .occlude()
                        .relative()
                        .w(px(WIDTH))
                        .p(px(PAD))
                        .rounded(px(22.))
                        .overflow_hidden()
                        .opacity(eased)
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .on_mouse_down_out(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                            // The button toggles it itself.
                            if !this.eq_view.button.get().contains(&event.position) {
                                this.close_equalizer(cx)
                            }
                        }))
                        .child(super::popover(22., eased))
                        .child(header)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .opacity(0.45 + 0.55 * lit)
                                .child(graph)
                                .child(labels),
                        )
                        .child(chips),
                ),
        )
        .with_priority(2)
        .into_any_element(),
    )
}

fn chip(
    name: &'static str,
    active: bool,
    preset: Option<&'static str>,
    root: &Root,
    cx: &mut Context<Root>,
) -> AnyElement {
    let key = SharedString::from(format!("eq-chip-{name}"));
    let hover = root.fades.value(&key);
    let target = if active { 1. } else { 0. };
    let pick = format!("{key}-on");
    root.fades
        .glide(pick.clone(), target, Duration::from_millis(220), target);
    let picked = root.fades.value_or(&pick, target);
    let idle = theme::mix(theme::glass(), theme::glass_hover(), hover);
    root.fades
        .pressable(div().id(key.clone()), &key)
        .h(px(30.))
        .px(px(13.))
        .flex()
        .items_center()
        .rounded_full()
        .cursor_pointer()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .bg(theme::mix(idle, theme::fg(), picked))
        .text_color(theme::mix(theme::fg(), theme::bg(), picked))
        .on_hover(root.fades.hover(key))
        .when_some(preset, |el, name| {
            el.on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.pick_preset(name, cx)))
        })
        .child(crate::i18n::tr(name))
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn paint_graph(
    bounds: Bounds<Pixels>,
    gains: &[f32; BANDS],
    character: &crate::eq::Character,
    lit: f32,
    accent: gpui::Rgba,
    line: gpui::Rgba,
    knob: gpui::Rgba,
    window: &mut Window,
) {
    let width = f32::from(bounds.size.width);
    let height = f32::from(bounds.size.height);
    let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
    let zero = y_of(0., height);

    // Flat line and the ±6 dB guides.
    for (db, alpha) in [(0., 1.), (6., 0.45), (-6., 0.45)] {
        let y = y_of(db, height);
        window.paint_quad(gpui::fill(
            Bounds::new(at(0., y - 0.5), gpui::size(px(width), px(1.))),
            gpui::Rgba {
                a: line.a * alpha,
                ..line
            },
        ));
    }

    let color = theme::mix(theme::fg_3(), accent, lit);
    let steps = 120;
    let points: Vec<(f32, f32)> = (0..=steps)
        .map(|i| {
            let x = width * i as f32 / steps as f32;
            let frequency = LOW * (HIGH / LOW).powf(i as f32 / steps as f32);
            let db =
                crate::eq::response(gains, character, frequency).clamp(-MAX_DB - 1., MAX_DB + 1.);
            (x, y_of(db, height))
        })
        .collect();

    let mut area = PathBuilder::fill();
    area.move_to(at(0., zero));
    for (x, y) in &points {
        area.line_to(at(*x, *y));
    }
    area.line_to(at(width, zero));
    area.close();
    if let Ok(path) = area.build() {
        window.paint_path(
            path,
            gpui::Rgba {
                a: 0.16 * (0.4 + 0.6 * lit),
                ..color
            },
        );
    }

    let mut curve = PathBuilder::stroke(px(2.5));
    if let Some((x, y)) = points.first() {
        curve.move_to(at(*x, *y));
    }
    for (x, y) in points.iter().skip(1) {
        curve.line_to(at(*x, *y));
    }
    if let Ok(path) = curve.build() {
        window.paint_path(path, color);
    }

    for (band, gain) in gains.iter().enumerate() {
        let x = x_of(FREQUENCIES[band], width);
        let y = y_of(*gain, height);
        let shadow = Bounds::new(
            at(x - KNOB / 2., y - KNOB / 2. + 1.),
            gpui::size(px(KNOB), px(KNOB)),
        );
        window.paint_quad(
            gpui::fill(shadow, gpui::hsla(0., 0., 0., 0.18)).corner_radii(px(KNOB / 2.)),
        );
        let body = Bounds::new(
            at(x - KNOB / 2., y - KNOB / 2.),
            gpui::size(px(KNOB), px(KNOB)),
        );
        window.paint_quad(gpui::fill(body, knob).corner_radii(px(KNOB / 2.)));
        let dot = 6.;
        window.paint_quad(
            gpui::fill(
                Bounds::new(at(x - dot / 2., y - dot / 2.), gpui::size(px(dot), px(dot))),
                color,
            )
            .corner_radii(px(dot / 2.)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_round_trip_and_snap_to_flat() {
        let height = GRAPH_H;
        for db in [-12., -6., 0., 4.5, 12.] {
            assert_eq!(db_of(y_of(db, height), height), db);
        }
        assert_eq!(db_of(y_of(0.6, height), height), 0.);
        assert_eq!(db_of(-50., height), MAX_DB);
        assert!(x_of(LOW, 300.).abs() < 0.01);
        assert!((x_of(HIGH, 300.) - 300.).abs() < 0.01);
        assert_eq!(label(2400.), "2.4k");
        assert_eq!(label(10000.), "10k");
        assert_eq!(label(60.), "60");
    }
}
