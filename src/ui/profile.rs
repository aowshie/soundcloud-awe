use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use gpui::{
    AnimationExt, AnyElement, ClickEvent, Context, Entity, FontWeight, MouseButton, MouseDownEvent,
    ObjectFit, PathPromptOptions, RenderImage, Window, div, img, prelude::*, px, svg,
};

use super::input::TextInput;
use super::{Root, artwork, glass};
use crate::api::{self, Profile, ProfileEdit};
use crate::theme;
use crate::thumb;

pub const BANNER_H: f32 = 232.;
const PROFILE_COPY: u64 = u64::MAX;
const BANNER_W: f32 = 1240.;
const BANNER_CAP: usize = 6;
const ART: f32 = 168.;
const VIEWER: f32 = 440.;
const EDITOR_W: f32 = 560.;
const UPLOAD_MAX: u64 = 24 * 1024 * 1024;
const NOTE_TIME: Duration = Duration::from_millis(2600);
const CHECK_DELAY: Duration = Duration::from_millis(450);
const BANNER_RATIO: f32 = 1240. / 260.;
const ZOOM_MAX: f32 = 4.;
const PREVIEW_MAX: u32 = 1800;
const BREAK: char = '\u{21b5}';
const NAME_MAX: usize = 50;
const URL_MAX: usize = 255;
const SHORT_MAX: usize = 35;
const BIO_MAX: usize = 4000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Upload {
    Avatar,
    Banner,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Check {
    Same,
    Checking,
    Free,
    Taken,
    Invalid,
    Unknown,
}

pub struct Editor {
    user: u64,
    original: String,
    checked: String,
    check: Check,
    name: Entity<TextInput>,
    permalink: Entity<TextInput>,
    first: Entity<TextInput>,
    last: Entity<TextInput>,
    city: Entity<TextInput>,
    country: Entity<TextInput>,
    bio: Entity<TextInput>,
    saving: bool,
    failed: bool,
}

#[derive(Default)]
pub struct State {
    banners: std::collections::HashMap<String, Arc<RenderImage>>,
    banner_loading: std::collections::HashSet<String>,
    pub editor: Option<Editor>,
    viewer: Option<(String, Option<Arc<RenderImage>>)>,
    upload: Option<Upload>,
    note: Option<&'static str>,
    cropper: Option<Cropper>,
}

impl State {
    /// Whether an editor or a picture covers the page.
    pub fn covers(&self) -> bool {
        self.editor.is_some() || self.cropper.is_some() || self.viewer.is_some()
    }
}

pub struct Cropper {
    user: u64,
    source: Arc<image::DynamicImage>,
    preview: Arc<RenderImage>,
    width: f32,
    height: f32,
    u: f32,
    v: f32,
    zoom: f32,
    drag: Option<(gpui::Point<gpui::Pixels>, f32, f32)>,
}

impl Cropper {
    fn crop(&self) -> (f32, f32, f32, f32) {
        let ratio = BANNER_RATIO;
        let cw = self.width.min(self.height * ratio) / self.zoom;
        let ch = cw / ratio;
        let x = (self.u * self.width - cw / 2.).clamp(0., (self.width - cw).max(0.));
        let y = (self.v * self.height - ch / 2.).clamp(0., (self.height - ch).max(0.));
        (x, y, cw, ch)
    }

    fn settle(&mut self) {
        let (x, y, cw, ch) = self.crop();
        self.u = (x + cw / 2.) / self.width;
        self.v = (y + ch / 2.) / self.height;
    }
}

pub fn valid_permalink(value: &str) -> bool {
    (1..=URL_MAX).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn input(
    placeholder: &'static str,
    text: &str,
    limit: usize,
    cx: &mut Context<Root>,
) -> Entity<TextInput> {
    let text = text.to_owned();
    cx.new(|cx| {
        let mut input = TextInput::new(crate::i18n::tr(placeholder), limit, cx);
        input.set_text(&text, cx);
        input
    })
}

impl Root {
    pub(super) fn request_banner(&mut self, url: String, cx: &mut Context<Self>) {
        if self.profile.banners.contains_key(&url)
            || !self.profile.banner_loading.insert(url.clone())
        {
            return;
        }
        let scale = self.scale;
        cx.spawn(async move |this, cx| {
            let source = url.clone();
            let image = cx
                .background_executor()
                .spawn(async move {
                    let wide = source.replace("-original.", "-t1240x260.");
                    let (_, bytes) = api::image(&wide).or_else(|| api::image(&source))?;
                    thumb::banner(&bytes, scale, BANNER_W, BANNER_H)
                })
                .await;
            this.update(cx, |this, cx| {
                this.profile.banner_loading.remove(&url);
                if let Some(image) = image {
                    if this.profile.banners.len() >= BANNER_CAP {
                        this.profile.banners.clear();
                    }
                    this.profile.banners.insert(url, image);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn open_viewer(&mut self, avatar: String, cx: &mut Context<Self>) {
        let scale = self.scale;
        self.profile.viewer = Some((avatar.clone(), None));
        self.fades.jump("profile-viewer", 0.);
        self.fades
            .glide("profile-viewer", 1., Duration::from_millis(220), 0.);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let source = avatar.replace("-t300x300.", "-t500x500.");
            let image = cx
                .background_executor()
                .spawn(async move {
                    let (_, bytes) = api::image(&source)?;
                    thumb::single(&bytes, scale, VIEWER)
                })
                .await;
            this.update(cx, |this, cx| {
                if let Some((url, slot)) = this.profile.viewer.as_mut()
                    && *url == avatar
                {
                    *slot = image;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn close_viewer(&mut self, cx: &mut Context<Self>) {
        self.profile.viewer = None;
        cx.notify();
    }

    fn profile_note(&mut self, note: &'static str, cx: &mut Context<Self>) {
        self.profile.note = Some(note);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(NOTE_TIME).await;
            this.update(cx, |this, cx| {
                if this.profile.note == Some(note) {
                    this.profile.note = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn copy_profile(&mut self, permalink: String, cx: &mut Context<Self>) {
        if !valid_permalink(&permalink) {
            return;
        }
        self.copy_link(
            PROFILE_COPY,
            format!("https://soundcloud.com/{permalink}"),
            cx,
        );
    }

    fn open_editor(&mut self, profile: &Profile, window: &mut Window, cx: &mut Context<Self>) {
        let bio: String = profile
            .description
            .chars()
            .map(|c| if c == '\n' { BREAK } else { c })
            .filter(|&c| c != '\r')
            .collect();
        let editor = Editor {
            user: profile.id,
            original: profile.permalink.to_lowercase(),
            checked: profile.permalink.to_lowercase(),
            check: Check::Same,
            name: input("Display name", &profile.name, NAME_MAX, cx),
            permalink: input("Profile URL", &profile.permalink, URL_MAX, cx),
            first: input("First name", &profile.first_name, SHORT_MAX, cx),
            last: input("Last name", &profile.last_name, SHORT_MAX, cx),
            city: input("City", &profile.city, SHORT_MAX, cx),
            country: input("Country code", &profile.country, 2, cx),
            bio: input("Bio", &bio, BIO_MAX, cx),
            saving: false,
            failed: false,
        };
        let focus = editor.name.read(cx).focus_handle().clone();
        self.profile.editor = Some(editor);
        self.fades.jump("profile-editor", 0.);
        self.fades
            .glide("profile-editor", 1., Duration::from_millis(240), 0.);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn sync_permalink(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.profile.editor.as_mut() else {
            return;
        };
        let text = editor.permalink.read(cx).text().trim().to_lowercase();
        if text == editor.checked {
            return;
        }
        editor.checked = text.clone();
        editor.check = if text == editor.original {
            Check::Same
        } else if valid_permalink(&text) {
            Check::Checking
        } else {
            Check::Invalid
        };
        if editor.check != Check::Checking {
            return;
        }
        let me = editor.user;
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CHECK_DELAY).await;
            let current = |this: &Root| {
                this.profile
                    .editor
                    .as_ref()
                    .is_some_and(|editor| editor.checked == text)
            };
            if !this.update(cx, |this, _| current(this)).unwrap_or(false) {
                return;
            }
            let probe = text.clone();
            let free = cx
                .background_executor()
                .spawn(async move { session.permalink_free(&probe, me) })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                if let Some(editor) = this
                    .profile
                    .editor
                    .as_mut()
                    .filter(|editor| editor.checked == text)
                {
                    editor.check = match free {
                        Some(true) => Check::Free,
                        Some(false) => Check::Taken,
                        None => Check::Unknown,
                    };
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn close_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.profile.editor = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn save_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.profile.editor.as_ref() else {
            return;
        };
        if editor.saving {
            return;
        }
        let read = |input: &Entity<TextInput>| input.read(cx).text().trim().to_owned();
        let edit = ProfileEdit {
            username: read(&editor.name),
            permalink: read(&editor.permalink).to_lowercase(),
            first_name: read(&editor.first),
            last_name: read(&editor.last),
            city: read(&editor.city),
            country_code: read(&editor.country).to_uppercase(),
            description: read(&editor.bio).replace(BREAK, "\n"),
        };
        let user = editor.user;
        let valid = !matches!(
            editor.check,
            Check::Taken | Check::Invalid | Check::Checking
        ) && !edit.username.is_empty()
            && valid_permalink(&edit.permalink)
            && (edit.country_code.is_empty()
                || (edit.country_code.len() == 2
                    && edit.country_code.bytes().all(|b| b.is_ascii_uppercase())));
        let Some(editor) = self.profile.editor.as_mut() else {
            return;
        };
        if !valid {
            editor.failed = true;
            cx.notify();
            return;
        }
        editor.saving = true;
        editor.failed = false;
        cx.notify();
        self.perform(
            move |session| session.profile_action(&edit),
            window.bounds(),
            cx,
            move |this, ok, cx| {
                if ok {
                    this.profile.editor = None;
                    this.after_profile_change(user, cx);
                } else if let Some(editor) = this.profile.editor.as_mut() {
                    editor.saving = false;
                    editor.failed = true;
                }
                cx.notify();
            },
        );
    }

    fn after_profile_change(&mut self, user: u64, cx: &mut Context<Self>) {
        self.load_user(user, true, cx);
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let me = cx
                .background_executor()
                .spawn(async move { session.me().ok() })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                if let Some(me) = me {
                    this.library.avatar = me.avatar.clone();
                    this.library.account = Some(me);
                    this.cache_account(cx);
                    this.fetch_images(cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn pick_image(&mut self, kind: Upload, window: &mut Window, cx: &mut Context<Self>) {
        if self.profile.upload.is_some() {
            return;
        }
        let Some(user) = self.library.user_id else {
            return;
        };
        let origin = self.session.clone();
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let parent = window.bounds();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                match kind {
                    Upload::Avatar => this.upload_image(kind, user, path, parent, cx),
                    Upload::Banner => this.open_cropper(user, path, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    fn upload_image(
        &mut self,
        kind: Upload,
        user: u64,
        path: PathBuf,
        parent: gpui::Bounds<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        let origin = self.session.clone();
        self.profile.upload = Some(kind);
        self.profile.note = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let prepared = cx
                .background_executor()
                .spawn(async move {
                    if std::fs::metadata(&path).ok()?.len() > UPLOAD_MAX {
                        return None;
                    }
                    let bytes = std::fs::read(&path).ok()?;
                    thumb::avatar_png(&bytes)
                })
                .await;
            let Some(prepared) = prepared else {
                this.update(cx, |this, cx| {
                    if this.same_session(&origin) {
                        this.uploaded(kind, user, false, cx)
                    }
                })
                .ok();
                return;
            };
            let encoded = base64::engine::general_purpose::STANDARD.encode(prepared);
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                this.perform(
                    move |session| session.avatar_action(encoded),
                    parent,
                    cx,
                    move |this, ok, cx| this.uploaded(kind, user, ok, cx),
                )
            })
            .ok();
        })
        .detach();
    }

    fn open_cropper(&mut self, user: u64, path: PathBuf, cx: &mut Context<Self>) {
        let origin = self.session.clone();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    if std::fs::metadata(&path).ok()?.len() > UPLOAD_MAX {
                        return None;
                    }
                    let bytes = std::fs::read(&path).ok()?;
                    let source = thumb::decode(&bytes)?;
                    let preview = thumb::preview(&source, PREVIEW_MAX);
                    Some((Arc::new(source), preview))
                })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                let Some((source, preview)) = loaded else {
                    this.profile_note("Couldn't upload the image.", cx);
                    return;
                };
                this.profile.cropper = Some(Cropper {
                    user,
                    width: source.width().max(1) as f32,
                    height: source.height().max(1) as f32,
                    source,
                    preview,
                    u: 0.5,
                    v: 0.5,
                    zoom: 1.,
                    drag: None,
                });
                this.fades.jump("profile-cropper", 0.);
                this.fades
                    .glide("profile-cropper", 1., Duration::from_millis(240), 0.);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn close_cropper(&mut self, cx: &mut Context<Self>) {
        self.profile.cropper = None;
        cx.notify();
    }

    fn zoom_cropper(&mut self, delta: f32, cx: &mut Context<Self>) {
        if let Some(cropper) = self.profile.cropper.as_mut() {
            cropper.zoom = (cropper.zoom * (1. + delta)).clamp(1., ZOOM_MAX);
            cropper.settle();
            cx.notify();
        }
    }

    fn save_banner(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(cropper) = self.profile.cropper.take() else {
            return;
        };
        if self.profile.upload.is_some() {
            return;
        }
        let (x, y, w, h) = cropper.crop();
        let source = cropper.source.clone();
        let user = cropper.user;
        let parent = window.bounds();
        let kind = Upload::Banner;
        self.profile.upload = Some(kind);
        self.profile.note = None;
        cx.notify();
        let session = self.session.clone();
        let origin = session.clone();
        cx.spawn(async move |this, cx| {
            let uploaded = cx
                .background_executor()
                .spawn(async move {
                    let jpeg = thumb::banner_crop(
                        &source,
                        x.round() as u32,
                        y.round() as u32,
                        (w.round() as u32).min(source.width() - x.round() as u32),
                        (h.round() as u32).min(source.height() - y.round() as u32),
                    )?;
                    drop(source);
                    session.upload_banner(&jpeg).ok()
                })
                .await;
            this.update(cx, |this, cx| {
                if !this.same_session(&origin) {
                    return;
                }
                match uploaded {
                    Some(url) => this.perform(
                        move |session| session.banner_action(&url),
                        parent,
                        cx,
                        move |this, ok, cx| this.uploaded(kind, user, ok, cx),
                    ),
                    None => this.uploaded(kind, user, false, cx),
                }
            })
            .ok();
        })
        .detach();
    }

    fn uploaded(&mut self, kind: Upload, user: u64, ok: bool, cx: &mut Context<Self>) {
        if self.profile.upload == Some(kind) {
            self.profile.upload = None;
        }
        if ok {
            self.after_profile_change(user, cx);
        } else {
            self.profile_note("Couldn't upload the image.", cx);
        }
        cx.notify();
    }
}

pub(super) fn chip(
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    root: &Root,
) -> gpui::Stateful<gpui::Div> {
    let hover = root.fades.value(id);
    root.fades
        .pressable(div().id(id), id)
        .flex_none()
        .h(px(32.))
        .px(px(12.))
        .flex()
        .items_center()
        .gap(px(6.))
        .rounded_full()
        .cursor_pointer()
        .text_size(px(12.5))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::fg())
        .bg(theme::mix(theme::shade(0.72), theme::shade(0.9), hover))
        .opacity(root.fades.dim(id))
        .on_hover(root.fades.hover(id))
        .child(svg().path(icon).size(px(14.)).text_color(theme::fg()))
        .child(crate::i18n::tr(label))
}

pub fn header(
    profile: &Profile,
    info: AnyElement,
    root: &Root,
    cx: &mut Context<Root>,
) -> AnyElement {
    let own = root.library.user_id == Some(profile.id);
    let banner = profile
        .banner
        .as_ref()
        .and_then(|url| root.profile.banners.get(url).cloned());
    let framed = profile.banner.is_some();
    let banner_hover = root.fades.value("profile-banner");
    let avatar_hover = root.fades.value("profile-avatar");
    let uploading = root.profile.upload;
    let avatar_url = profile.avatar.clone();
    let avatar = div()
        .id("profile-avatar")
        .relative()
        .flex_none()
        .size(px(ART))
        .rounded_full()
        .overflow_hidden()
        .bg(theme::card())
        .when(avatar_url.is_some(), |el| el.cursor_pointer())
        .on_hover(root.fades.hover("profile-avatar"))
        .on_click({
            let avatar_url = avatar_url.clone();
            let name = profile.name.clone();
            cx.listener(move |this, _: &ClickEvent, _, cx| {
                if let Some(url) = avatar_url.clone() {
                    this.picture.viewer_name = name.clone();
                    this.open_viewer(url, cx)
                }
            })
        })
        .on_mouse_down(gpui::MouseButton::Right, {
            let name = profile.name.clone();
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                if let Some(url) = avatar_url.clone() {
                    cx.stop_propagation();
                    this.open_image_menu(url, name.clone(), event.position, cx)
                }
            })
        })
        .child(artwork(
            root.image(profile.avatar.as_ref(), ART),
            ART,
            ART / 2.,
        ))
        .when(own, |el| {
            let busy = uploading == Some(Upload::Avatar);
            let shown = if busy { 1. } else { avatar_hover };
            el.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded_full()
                    .bg(gpui::Rgba {
                        r: 0.,
                        g: 0.,
                        b: 0.,
                        a: 0.42 * shown,
                    })
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(shown)
                    .child(if busy {
                        spinner("profile-avatar-spinner", 28.).into_any_element()
                    } else {
                        chip("profile-avatar-edit", "icons/edit.svg", "Edit", root)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.pick_image(Upload::Avatar, window, cx)
                            }))
                            .into_any_element()
                    }),
            )
        });
    div()
        .id("profile-banner")
        .relative()
        .w_full()
        .min_h(px(BANNER_H))
        .flex()
        .rounded(px(20.))
        .overflow_hidden()
        .when(framed, |el| el.bg(theme::card()))
        .on_hover(root.fades.hover("profile-banner"))
        .children(banner.map(|image| {
            img(image)
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .object_fit(ObjectFit::Cover)
        }))
        .when(framed, |el| {
            el.child(div().absolute().inset_0().bg(gpui::linear_gradient(
                90.,
                gpui::linear_color_stop(theme::shade(0.78), 0.),
                gpui::linear_color_stop(theme::shade(0.08), 1.),
            )))
        })
        .child(
            div()
                .relative()
                .w_full()
                .min_h(px(BANNER_H))
                .py(px(28.))
                .pl(px(if framed { 32. } else { 0. }))
                .pr(px(24.))
                .flex()
                .items_center()
                .gap(px(28.))
                .child(avatar)
                .child(info),
        )
        .when(own, |el| {
            let busy = uploading == Some(Upload::Banner);
            let shown = if busy { 1. } else { banner_hover };
            el.child(
                div()
                    .absolute()
                    .top(px(14.))
                    .right(px(14.))
                    .opacity(shown)
                    .child(if busy {
                        div()
                            .size(px(32.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(theme::shade(0.8))
                            .child(spinner("profile-banner-spinner", 18.))
                            .into_any_element()
                    } else {
                        chip("profile-banner-edit", "icons/edit.svg", "Edit banner", root)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.pick_image(Upload::Banner, window, cx)
                            }))
                            .into_any_element()
                    }),
            )
        })
        .into_any_element()
}

pub fn actions(profile: &Profile, root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let own = root.library.user_id == Some(profile.id);
    let permalink = profile.permalink.clone();
    let stamp = root.copied_stamp(PROFILE_COPY);
    let editable = profile.clone();
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(8.))
        .children(root.profile.note.map(|note| {
            div()
                .text_size(px(12.5))
                .text_color(theme::fg_3())
                .child(crate::i18n::tr(note))
        }))
        .when(valid_permalink(&permalink), |el| {
            el.child(
                action_pill("profile-copy", "icons/link.svg", "Share", stamp, root).on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.copy_profile(permalink.clone(), cx)
                    }),
                ),
            )
        })
        .when(own, |el| {
            el.child(
                action_pill("profile-edit", "icons/edit.svg", "Edit", None, root).on_click(
                    cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.open_editor(&editable, window, cx)
                    }),
                ),
            )
        })
        .into_any_element()
}

fn action_pill(
    id: &'static str,
    icon: &'static str,
    label: &'static str,
    stamp: Option<usize>,
    root: &Root,
) -> gpui::Stateful<gpui::Div> {
    let hover = root.fades.value(id);
    root.fades
        .pressable(div().id(id), id)
        .flex_none()
        .h(px(34.))
        .pl(px(10.))
        .pr(px(14.))
        .flex()
        .items_center()
        .gap(px(7.))
        .rounded_full()
        .cursor_pointer()
        .text_size(px(13.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .bg(theme::mix(theme::glass(), theme::glass_hover(), hover))
        .opacity(root.fades.dim(id))
        .on_hover(root.fades.hover(id))
        .child(if stamp.is_some() {
            super::player::link_glyph(id.into(), 15., theme::fg(), stamp)
        } else {
            svg()
                .path(icon)
                .size(px(15.))
                .text_color(theme::mix(theme::fg_2(), theme::fg(), hover))
                .into_any_element()
        })
        .child(crate::i18n::tr(label))
}

fn backdrop(id: &'static str, amount: f32, cx: &mut Context<Root>) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::Rgba {
            r: 0.,
            g: 0.,
            b: 0.,
            a: 0.62 * amount,
        })
        .opacity(amount)
        .on_scroll(|_, _, cx| cx.stop_propagation())
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                if id == "profile-viewer" {
                    this.close_viewer(cx)
                } else if id == "profile-cropper" {
                    this.close_cropper(cx)
                } else if this
                    .profile
                    .editor
                    .as_ref()
                    .is_some_and(|editor| !editor.saving)
                {
                    this.close_editor(window, cx)
                }
            }),
        )
}

pub fn overlays(root: &Root, cx: &mut Context<Root>) -> Option<AnyElement> {
    if let Some(editor) = root.profile.editor.as_ref() {
        return Some(editor_panel(editor, root, cx));
    }
    if let Some(cropper) = root.profile.cropper.as_ref() {
        return Some(cropper_panel(cropper, root, cx));
    }
    let (url, image) = root.profile.viewer.as_ref()?;
    let url = url.clone();
    let amount = root.fades.value_or("profile-viewer", 1.).clamp(0., 1.);
    let side = VIEWER.min(root.viewport_h - 160.).max(160.);
    Some(
        backdrop("profile-viewer", amount, cx)
            .child(
                div()
                    .id("viewer-image")
                    .size(px(side))
                    .rounded(px(24.))
                    .overflow_hidden()
                    .bg(theme::card())
                    .shadow_lg()
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let name = this.picture.viewer_name.clone();
                            this.open_image_menu(url.clone(), name, event.position, cx)
                        }),
                    )
                    .children(image.clone().map(|image| img(image).size_full())),
            )
            .into_any_element(),
    )
}

fn label(text: &'static str) -> impl IntoElement {
    div()
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme::fg_3())
        .child(crate::i18n::tr(text))
}

fn labelled(
    id: &'static str,
    text: &'static str,
    input: &Entity<TextInput>,
    root: &Root,
    cx: &mut Context<Root>,
) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(label(text))
        .child(super::field::field(id, input, None, root, cx))
}

fn editor_panel(editor: &Editor, root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let amount = root.fades.value_or("profile-editor", 1.).clamp(0., 1.);
    let saving = editor.saving;
    let save_hover = root.fades.value("profile-save");
    let url = div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(label("Profile URL"))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.))
                .child(
                    div()
                        .flex_none()
                        .text_color(theme::fg_3())
                        .child("soundcloud.com/"),
                )
                .child(div().flex_1().min_w_0().child(super::field::field(
                    "edit-permalink",
                    &editor.permalink,
                    None,
                    root,
                    cx,
                ))),
        )
        .children(
            match editor.check {
                Check::Checking => Some(("Checking...", theme::fg_3())),
                Check::Free => Some(("This URL is available", gpui::rgb(0x34c759))),
                Check::Taken => Some(("This URL is already taken", gpui::rgb(0xff453a))),
                Check::Invalid => Some(("Use only letters, numbers, - and _", gpui::rgb(0xff453a))),
                Check::Same | Check::Unknown => None,
            }
            .map(|(text, color)| {
                div()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(color)
                    .child(crate::i18n::tr(text))
            }),
        );
    let panel = div()
        .id("profile-editor-panel")
        .w(px(EDITOR_W))
        .max_h(px((root.viewport_h - 80.).max(320.)))
        .p(px(28.))
        .flex()
        .flex_col()
        .gap(px(18.))
        .rounded(px(24.))
        .bg(theme::bg())
        .border_1()
        .border_color(theme::stroke())
        .shadow_lg()
        .overflow_y_scroll()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(20.))
                        .line_height(px(26.))
                        .font_weight(FontWeight::BOLD)
                        .child(crate::i18n::tr("Edit profile")),
                )
                .child(
                    root.fades
                        .pressable(div().id("profile-editor-close"), "profile-editor-close")
                        .size(px(32.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .cursor_pointer()
                        .bg(theme::mix(
                            theme::clear(),
                            theme::glass(),
                            root.fades.value("profile-editor-close"),
                        ))
                        .on_hover(root.fades.hover("profile-editor-close"))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            if !this.profile.editor.as_ref().is_some_and(|e| e.saving) {
                                this.close_editor(window, cx)
                            }
                        }))
                        .child(
                            svg()
                                .path("icons/close.svg")
                                .size(px(14.))
                                .text_color(theme::fg_2()),
                        ),
                ),
        )
        .child(labelled(
            "edit-name",
            "Display name",
            &editor.name,
            root,
            cx,
        ))
        .child(url)
        .child(
            div()
                .flex()
                .gap(px(12.))
                .child(labelled(
                    "edit-first",
                    "First name",
                    &editor.first,
                    root,
                    cx,
                ))
                .child(labelled("edit-last", "Last name", &editor.last, root, cx)),
        )
        .child(
            div()
                .flex()
                .gap(px(12.))
                .child(labelled("edit-city", "City", &editor.city, root, cx))
                .child(
                    div()
                        .w(px(140.))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .child(label("Country code"))
                        .child(super::field::field(
                            "edit-country",
                            &editor.country,
                            None,
                            root,
                            cx,
                        )),
                ),
        )
        .child(labelled("edit-bio", "Bio", &editor.bio, root, cx))
        .child(
            div()
                .pt(px(6.))
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.5))
                        .text_color(theme::fg_3())
                        .when(editor.failed, |el| {
                            el.child(crate::i18n::tr("Couldn't save changes."))
                        })
                        .when(saving, |el| el.child(crate::i18n::tr("Saving..."))),
                )
                .child(
                    root.fades
                        .pressable(div().id("profile-cancel"), "profile-cancel")
                        .h(px(36.))
                        .px(px(16.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .cursor_pointer()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(13.))
                        .child(glass(18., root.fades.value("profile-cancel")))
                        .on_hover(root.fades.hover("profile-cancel"))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            if !this.profile.editor.as_ref().is_some_and(|e| e.saving) {
                                this.close_editor(window, cx)
                            }
                        }))
                        .child(crate::i18n::tr("Cancel")),
                )
                .child(
                    root.fades
                        .pressable(div().id("profile-save"), "profile-save")
                        .h(px(36.))
                        .px(px(18.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .cursor_pointer()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(13.))
                        .bg(theme::accent())
                        .text_color(theme::on_accent())
                        .opacity(if saving { 0.5 } else { 0.9 + 0.1 * save_hover })
                        .on_hover(root.fades.hover("profile-save"))
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.save_profile(window, cx)
                        }))
                        .child(crate::i18n::tr("Save changes")),
                ),
        );
    backdrop("profile-editor", amount, cx)
        .child(panel)
        .into_any_element()
}

fn spinner(id: &'static str, size: f32) -> impl IntoElement {
    svg()
        .path("icons/spinner.svg")
        .size(px(size))
        .text_color(gpui::white())
        .with_animation(
            id,
            gpui::Animation::new(Duration::from_millis(900)).repeat(),
            |svg, delta| {
                svg.with_transformation(gpui::Transformation::rotate(gpui::radians(
                    delta * std::f32::consts::TAU,
                )))
            },
        )
}

fn round_button(id: &'static str, label: &'static str, root: &Root) -> gpui::Stateful<gpui::Div> {
    let hover = root.fades.value(id);
    root.fades
        .pressable(div().id(id), id)
        .size(px(30.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .cursor_pointer()
        .bg(theme::mix(theme::glass(), theme::glass_hover(), hover))
        .text_size(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .on_hover(root.fades.hover(id))
        .child(label)
}

fn cropper_panel(cropper: &Cropper, root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let amount = root.fades.value_or("profile-cropper", 1.).clamp(0., 1.);
    let frame_w = (root.viewport - 160.).clamp(320., 900.);
    let frame_h = frame_w / BANNER_RATIO;
    let (x, y, cw, _) = cropper.crop();
    let scale = frame_w / cw;
    let shown_w = cropper.width * scale;
    let shown_h = cropper.height * scale;
    let busy = root.profile.upload.is_some();
    let frame = div()
        .id("cropper-frame")
        .relative()
        .w(px(frame_w))
        .h(px(frame_h))
        .rounded(px(14.))
        .overflow_hidden()
        .bg(theme::card())
        .cursor(if cropper.drag.is_some() {
            gpui::CursorStyle::ClosedHand
        } else {
            gpui::CursorStyle::OpenHand
        })
        .child(
            img(cropper.preview.clone())
                .absolute()
                .left(px(-x * scale))
                .top(px(-y * scale))
                .w(px(shown_w))
                .h(px(shown_h))
                .object_fit(ObjectFit::Fill),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if let Some(cropper) = this.profile.cropper.as_mut() {
                    cropper.drag = Some((event.position, cropper.u, cropper.v));
                }
            }),
        )
        .on_mouse_move(
            cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                let Some(cropper) = this.profile.cropper.as_mut() else {
                    return;
                };
                let Some((start, u, v)) = cropper.drag else {
                    return;
                };
                if event.pressed_button != Some(MouseButton::Left) {
                    cropper.drag = None;
                    cx.notify();
                    return;
                }
                let dx = f32::from(event.position.x - start.x) / scale;
                let dy = f32::from(event.position.y - start.y) / scale;
                cropper.u = u - dx / cropper.width;
                cropper.v = v - dy / cropper.height;
                cropper.settle();
                cx.notify();
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _: &gpui::MouseUpEvent, _, cx| {
                if let Some(cropper) = this.profile.cropper.as_mut() {
                    cropper.drag = None;
                    cx.notify();
                }
            }),
        )
        .on_scroll(cx.listener(|this, event: &gpui::ScrollEvent, _, cx| {
            cx.stop_propagation();
            let delta = f32::from(event.delta.pixel_delta(px(36.)).y);
            this.zoom_cropper(delta / 400., cx);
        }));
    let percent = format!("{}%", (cropper.zoom * 100.).round() as i32);
    let panel = div()
        .id("profile-cropper-panel")
        .p(px(24.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .rounded(px(24.))
        .bg(theme::bg())
        .border_1()
        .border_color(theme::stroke())
        .shadow_lg()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            div()
                .text_size(px(20.))
                .line_height(px(26.))
                .font_weight(FontWeight::BOLD)
                .child(crate::i18n::tr("Edit banner")),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(theme::fg_3())
                .child(crate::i18n::tr(
                    "Drag to move, scroll to zoom. 1240 \u{d7} 260",
                )),
        )
        .child(frame)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(round_button("cropper-out", "\u{2212}", root).on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| this.zoom_cropper(-0.15, cx)),
                ))
                .child(
                    div()
                        .min_w(px(52.))
                        .flex()
                        .justify_center()
                        .text_size(px(13.))
                        .text_color(theme::fg_2())
                        .child(percent),
                )
                .child(round_button("cropper-in", "+", root).on_click(
                    cx.listener(|this, _: &ClickEvent, _, cx| this.zoom_cropper(0.15, cx)),
                ))
                .child(div().flex_1())
                .child(
                    root.fades
                        .pressable(div().id("cropper-cancel"), "cropper-cancel")
                        .h(px(36.))
                        .px(px(16.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .cursor_pointer()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(13.))
                        .child(glass(18., root.fades.value("cropper-cancel")))
                        .on_hover(root.fades.hover("cropper-cancel"))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.close_cropper(cx)))
                        .child(crate::i18n::tr("Cancel")),
                )
                .child(
                    root.fades
                        .pressable(div().id("cropper-save"), "cropper-save")
                        .h(px(36.))
                        .px(px(18.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .cursor_pointer()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(13.))
                        .bg(theme::accent())
                        .text_color(theme::on_accent())
                        .opacity(if busy { 0.5 } else { 1. })
                        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                            this.save_banner(window, cx)
                        }))
                        .child(crate::i18n::tr("Save changes")),
                ),
        );
    backdrop("profile-cropper", amount, cx)
        .child(panel)
        .into_any_element()
}
