//! Covers and avatars: a menu to copy or save the picture, and a short note when it is done.

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, Pixels, Point, SharedString, Window, div,
    prelude::*, px, svg,
};

use super::Root;
use crate::theme;

const WIDTH: f32 = 236.;
const ROW: f32 = 34.;
const PAD: f32 = 6.;
const EDGE: f32 = 8.;
const NOTE: Duration = Duration::from_millis(1800);

pub struct ImageMenu {
    url: String,
    /// What the file is called when saved, without the extension.
    name: String,
    at: Point<Pixels>,
    stamp: usize,
}

#[derive(Default)]
pub struct Picture {
    menu: Option<ImageMenu>,
    note: Option<(Instant, &'static str)>,
    stamp: usize,
    busy: bool,
    /// What the picture in the viewer is of, for saving it.
    pub(super) viewer_name: String,
}

#[derive(Clone, Copy)]
enum Entry {
    Copy,
    Save,
}

/// A file name from a title: what Windows and macOS refuse taken out.
fn file_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let clean: String = clean
        .trim_matches(|c: char| c == '.' || c == ' ')
        .chars()
        .take(120)
        .collect();
    if clean.is_empty() {
        "cover".into()
    } else {
        clean
    }
}

fn extension(format: gpui::ImageFormat) -> &'static str {
    match format {
        gpui::ImageFormat::Png => "png",
        gpui::ImageFormat::Webp => "webp",
        gpui::ImageFormat::Gif => "gif",
        _ => "jpg",
    }
}

fn downloads() -> std::path::PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(std::path::PathBuf::from);
    home.map(|home| home.join("Downloads"))
        .filter(|dir| dir.is_dir())
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_default()
}

impl Root {
    pub(super) fn open_image_menu(
        &mut self,
        url: String,
        name: String,
        at: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.close_menu(cx);
        self.picture.stamp = self.picture.stamp.wrapping_add(1);
        self.picture.menu = Some(ImageMenu {
            url,
            name,
            at,
            stamp: self.picture.stamp,
        });
        cx.notify();
    }

    fn close_image_menu(&mut self, cx: &mut Context<Self>) {
        if self.picture.menu.take().is_some() {
            cx.notify();
        }
    }

    fn picture_note(&mut self, note: &'static str, cx: &mut Context<Self>) {
        self.picture.note = Some((Instant::now(), note));
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTE).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }

    fn run_image_entry(&mut self, entry: Entry, cx: &mut Context<Self>) {
        let Some(menu) = self.picture.menu.take() else {
            return;
        };
        cx.notify();
        if self.picture.busy {
            return;
        }
        self.picture.busy = true;
        let url = menu.url;
        match entry {
            Entry::Copy => {
                cx.spawn(async move |this, cx| {
                    let found = cx
                        .background_executor()
                        .spawn(async move { crate::api::full_image(&url) })
                        .await;
                    this.update(cx, |this, cx| {
                        this.picture.busy = false;
                        match found {
                            Some((format, bytes)) => {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_image(
                                    &gpui::Image::from_bytes(format, bytes),
                                ));
                                this.picture_note("Image copied", cx);
                            }
                            None => this.picture_note("Couldn't load the image", cx),
                        }
                    })
                    .ok();
                })
                .detach();
            }
            Entry::Save => {
                let name = file_name(&menu.name);
                cx.spawn(async move |this, cx| {
                    let found = cx
                        .background_executor()
                        .spawn(async move { crate::api::full_image(&url) })
                        .await;
                    let Some((format, bytes)) = found else {
                        this.update(cx, |this, cx| {
                            this.picture.busy = false;
                            this.picture_note("Couldn't load the image", cx)
                        })
                        .ok();
                        return;
                    };
                    let suggested = format!("{name}.{}", extension(format));
                    let Ok(chosen) = this.update(cx, |_, cx| {
                        cx.prompt_for_new_path(&downloads(), Some(&suggested))
                    }) else {
                        return;
                    };
                    let path = chosen.await.ok().and_then(Result::ok).flatten();
                    let saved = match path {
                        Some(path) => Some(
                            cx.background_executor()
                                .spawn(async move { std::fs::write(path, bytes).is_ok() })
                                .await,
                        ),
                        None => None,
                    };
                    this.update(cx, |this, cx| {
                        this.picture.busy = false;
                        match saved {
                            Some(true) => this.picture_note("Image saved", cx),
                            Some(false) => this.picture_note("Couldn't save the image", cx),
                            None => cx.notify(),
                        }
                    })
                    .ok();
                })
                .detach();
            }
        }
    }
}

pub fn render(root: &Root, window: &mut Window, cx: &mut Context<Root>) -> Vec<AnyElement> {
    let mut out = Vec::new();
    out.extend(note(root, window));
    let Some(menu) = root.picture.menu.as_ref() else {
        return out;
    };
    let entries = [
        (Entry::Copy, "icons/copy.svg", "Copy image"),
        (Entry::Save, "icons/download.svg", "Save image"),
    ];
    let rows = entries
        .into_iter()
        .enumerate()
        .map(|(index, (entry, icon, label))| {
            let key = SharedString::from(format!("image-menu-{}-{index}", menu.stamp));
            let hover = root.fades.value(&key);
            root.fades
                .pressable(div().id(key.clone()), &key)
                .h(px(ROW))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(10.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::mix(theme::fg_2(), theme::fg(), hover))
                .bg(theme::mix(theme::clear(), theme::glass_hover(), hover))
                .on_hover(root.fades.hover(key))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    this.run_image_entry(entry, cx)
                }))
                .child(
                    svg()
                        .path(icon)
                        .flex_none()
                        .size(px(16.))
                        .text_color(theme::mix(theme::icon(), theme::icon_hover(), hover)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(crate::i18n::tr(label)),
                )
        });
    let height = entries.len() as f32 * ROW + 2. * PAD;
    let x = f32::from(menu.at.x)
        .min(root.viewport - WIDTH - EDGE)
        .max(EDGE);
    let below = f32::from(menu.at.y);
    let y = if below + height + EDGE > root.viewport_h {
        (below - height).max(EDGE)
    } else {
        below
    };
    out.push(
        gpui::deferred(
            div()
                .id("image-menu")
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(WIDTH))
                .p(px(PAD))
                .rounded(px(14.))
                .overflow_hidden()
                .occlude()
                .flex()
                .flex_col()
                .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_image_menu(cx)))
                .child(super::popover(14., 1.))
                .children(rows),
        )
        .with_priority(3)
        .into_any_element(),
    );
    out
}

/// "Image copied" and the like, faded in and out at the top of the window.
fn note(root: &Root, window: &mut Window) -> Option<AnyElement> {
    let (at, text) = root.picture.note?;
    let elapsed = at.elapsed();
    if elapsed > NOTE {
        return None;
    }
    window.request_animation_frame();
    let left = (NOTE - elapsed).as_secs_f32();
    let shown = (left / 0.25).min(elapsed.as_secs_f32() / 0.15).min(1.);
    Some(
        gpui::deferred(
            div()
                .absolute()
                .top(px(64.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .opacity(shown)
                .child(
                    div()
                        .px(px(14.))
                        .py(px(6.))
                        .rounded_full()
                        .border_1()
                        .border_color(theme::stroke())
                        .bg(theme::fade(
                            theme::mix(theme::bg(), theme::card(), 0.5),
                            0.96,
                        ))
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::fg())
                        .child(crate::i18n::tr(text)),
                ),
        )
        .with_priority(4)
        .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_safe() {
        assert_eq!(file_name("AC/DC: Back in Black?"), "AC DC Back in Black");
        assert_eq!(file_name("  ...  "), "cover");
        assert_eq!(file_name("Кино — Группа крови"), "Кино — Группа крови");
        assert_eq!(file_name(&"x".repeat(300)).len(), 120);
    }
}
