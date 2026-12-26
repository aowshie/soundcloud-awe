use std::time::Duration;

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, SharedString, div, img, prelude::*, px, svg,
};

use super::{Root, Updating, artwork, switch};
use crate::i18n::ru;
use crate::settings::{
    AppIcon, Buttons, Content, Dock, Lang, OnPause, SearchPlace, Settings, Side, StatusText, Theme,
    Timer,
};
use crate::theme;

const WIDTH: f32 = 352.;
const TRACK: f32 = 36.;
const KNOB: f32 = 16.;
const ICON: f32 = 20.;
const INSET: f32 = 10.;
const ROW: f32 = 46.;
const PILL: f32 = 12.;
const SLIDE: Duration = Duration::from_millis(320);
pub const ICONS: [AppIcon; 4] = [AppIcon::One, AppIcon::Two, AppIcon::Three, AppIcon::Four];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Main,
    Discord,
    AppIcon,
    TopBar,
    Dock,
}

fn tr(en: &'static str, ru_text: &'static str) -> &'static str {
    if ru() { ru_text } else { en }
}

pub fn icon_bytes(icon: AppIcon) -> &'static [u8] {
    match icon {
        AppIcon::One => include_bytes!("../../assets/appicons/1.png"),
        AppIcon::Two => include_bytes!("../../assets/appicons/2.png"),
        AppIcon::Three => include_bytes!("../../assets/appicons/3.png"),
        AppIcon::Four => include_bytes!("../../assets/appicons/4.png"),
    }
}

fn sharp(bytes: &[u8], size: u32) -> Option<Vec<u8>> {
    let image = image::load_from_memory(bytes).ok()?;
    let resized = image.resize_exact(size, size, image::imageops::FilterType::Lanczos3);
    let mut out = std::io::Cursor::new(Vec::new());
    resized.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

pub fn icon_images(scale: f32) -> Vec<[std::sync::Arc<gpui::Image>; 2]> {
    let image = |bytes: &'static [u8], size: f32| {
        let pixels = (size * scale.clamp(1., 4.)).round() as u32;
        let data = sharp(bytes, pixels).unwrap_or_else(|| bytes.to_vec());
        std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, data))
    };
    ICONS
        .iter()
        .map(|icon| {
            let bytes = icon_bytes(*icon);
            [image(bytes, ICON_SMALL), image(bytes, APP_ICON - 10.)]
        })
        .collect()
}

const ICON_SMALL: f32 = 24.;

fn icon_index(icon: AppIcon) -> usize {
    ICONS.iter().position(|item| *item == icon).unwrap_or(0)
}

fn glyph(path: &'static str) -> gpui::Svg {
    svg()
        .path(path)
        .flex_none()
        .size(px(ICON))
        .text_color(theme::fg_2())
}

pub(super) fn toggle(
    id: &'static str,
    on: bool,
    root: &Root,
    cx: &mut Context<Root>,
    change: fn(&mut Settings, bool),
) -> AnyElement {
    let target = if on { 1. } else { 0. };
    let key = format!("{id}-on");
    root.fades
        .glide(key.clone(), target, Duration::from_millis(260), target);
    let value = root.fades.value_or(&key, target);
    let pressed = root.fades.pressed(id);
    let stretch = 3. * pressed;
    let travel = TRACK - KNOB - 4.;
    root.fades
        .pressable(div().id(id), id)
        .flex_none()
        .relative()
        .w(px(TRACK))
        .h(px(KNOB + 4.))
        .rounded_full()
        .cursor_pointer()
        .bg(theme::mix(theme::glass_hover(), theme::fg_3(), value))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            change(&mut this.settings, !on);
            this.save_settings(cx);
        }))
        .child(
            div()
                .absolute()
                .top(px(2.))
                .left(px(2. + travel * value - stretch * value))
                .w(px(KNOB + stretch))
                .h(px(KNOB))
                .rounded_full()
                .bg(gpui::rgb(0xffffff))
                .shadow(vec![gpui::BoxShadow {
                    color: gpui::hsla(0., 0., 0., 0.16),
                    offset: gpui::point(px(0.), px(1.)),
                    blur_radius: px(2.),
                    spread_radius: px(0.),
                    inset: false,
                }]),
        )
        .into_any_element()
}

fn choice<T: Copy + PartialEq + 'static>(
    id: &'static str,
    options: &[(T, &'static str)],
    active: T,
    root: &Root,
    cx: &mut Context<Root>,
    change: fn(&mut Settings, T),
) -> AnyElement {
    let choices = options
        .iter()
        .map(|&(value, label)| switch::Choice {
            badge: None,
            label: label.into(),
            icon: None,
            active: value == active,
            on_click: Box::new(cx.listener(move |this, _: &ClickEvent, _, cx| {
                change(&mut this.settings, value);
                this.save_settings(cx);
            })),
        })
        .collect();
    div()
        .relative()
        .flex_none()
        .p(px(3.))
        .rounded_full()
        .bg(theme::glass())
        .child(switch::render(id, 13., choices, root, cx))
        .into_any_element()
}

fn name(text: &'static str) -> impl IntoElement {
    div()
        .flex_1()
        .min_w_0()
        .text_size(px(15.))
        .line_height(px(20.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

fn row(icon: &'static str, title: &'static str, control: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(12.))
        .min_h(px(ROW))
        .px(px(INSET))
        .py(px(6.))
        .child(glyph(icon))
        .child(name(title))
        .child(div().ml_auto().child(control))
        .into_any_element()
}

fn stacked(title: &'static str, control: AnyElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_start()
        .gap(px(8.))
        .px(px(INSET))
        .pt(px(6.))
        .pb(px(10.))
        .child(
            div()
                .text_size(px(14.))
                .line_height(px(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::fg_2())
                .child(title),
        )
        .child(control)
        .into_any_element()
}

fn nav_row(
    id: &'static str,
    (icon, title): (&'static str, &'static str),
    value: AnyElement,
    screen: Screen,
    root: &Root,
    cx: &mut Context<Root>,
) -> AnyElement {
    let hover = root.fades.value(id);
    root.fades
        .pressable(div().id(id), id)
        .rounded(px(PILL))
        .flex()
        .items_center()
        .gap(px(12.))
        .min_h(px(ROW))
        .px(px(INSET))
        .py(px(6.))
        .cursor_pointer()
        .opacity(root.fades.dim(id))
        .on_hover(root.fades.hover(id))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.settings_go(screen, cx)))
        .child(glyph(icon).text_color(theme::mix(theme::fg_2(), theme::fg(), hover)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(15.))
                .line_height(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::mix(
                    theme::fade(theme::fg(), 0.85),
                    theme::fg(),
                    hover,
                ))
                .child(title),
        )
        .child(
            div()
                .text_size(px(14.))
                .text_color(theme::mix(theme::fg_3(), theme::fg_2(), hover))
                .child(value),
        )
        .child(
            svg()
                .path("icons/chevron_right.svg")
                .size(px(14.))
                .flex_none()
                .text_color(theme::mix(theme::fg_3(), theme::fg(), hover)),
        )
        .into_any_element()
}

fn section(
    title: Option<&'static str>,
    lines: bool,
    rows: Vec<AnyElement>,
    foot: Option<&'static str>,
    root: &Root,
    cx: &mut Context<Root>,
) -> AnyElement {
    let closed = title.is_some_and(|title| root.settings_closed.contains(title));
    let open_key = format!("section-open-{}", title.unwrap_or(""));
    let open_target = if closed { 0. } else { 1. };
    root.fades.glide(
        open_key.clone(),
        open_target,
        Duration::from_millis(260),
        open_target,
    );
    let open = root.fades.value_or(&open_key, open_target);
    let count = rows.len();
    let rows: Vec<AnyElement> = rows
        .into_iter()
        .enumerate()
        .flat_map(|(index, row)| {
            let line = (lines && index + 1 < count).then(divider);
            std::iter::once(row).chain(line)
        })
        .collect();
    let header = title.map(|title| {
        let id = SharedString::from(format!("section-{title}"));
        let hover = root.fades.value(&id);
        let target = if closed { 0. } else { 1. };
        let turn_key = format!("section-turn-{title}");
        root.fades
            .glide(turn_key.clone(), target, Duration::from_millis(220), target);
        let turn = root.fades.value_or(&turn_key, target);
        root.fades
            .pressable(div().id(id.clone()), &id)
            .flex()
            .items_center()
            .justify_between()
            .h(px(30.))
            .px(px(INSET))
            .cursor_pointer()
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme::mix(theme::fg_3(), theme::fg_2(), hover))
            .on_hover(root.fades.hover(id))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if !this.settings_closed.remove(title) {
                    this.settings_closed.insert(title);
                }
                cx.notify();
            }))
            .child(title)
            .child(
                svg()
                    .path("icons/chevron_right.svg")
                    .size(px(13.))
                    .text_color(theme::mix(theme::fg_3(), theme::fg_2(), hover))
                    .with_transformation(gpui::Transformation::rotate(gpui::radians(
                        std::f32::consts::FRAC_PI_2 * turn,
                    ))),
            )
    });
    div()
        .flex()
        .flex_col()
        .children(header)
        .when(!closed, |el| {
            el.child(
                div()
                    .flex()
                    .flex_col()
                    .opacity(open)
                    .mt(px(-6. * (1. - open)))
                    .children(rows),
            )
            .children(foot.map(|text| {
                div()
                    .pt(px(6.))
                    .px(px(INSET))
                    .opacity(open)
                    .text_size(px(12.5))
                    .line_height(px(17.))
                    .text_color(theme::fg_3())
                    .child(text)
            }))
        })
        .into_any_element()
}

fn divider() -> AnyElement {
    div()
        .h(px(1.))
        .ml(px(INSET + ICON + 12.))
        .mr(px(INSET))
        .bg(theme::fade(theme::stroke(), 0.7))
        .into_any_element()
}

fn large(title: &'static str) -> impl IntoElement {
    div()
        .px(px(INSET))
        .pb(px(2.))
        .font_family(DISPLAY)
        .text_size(px(30.))
        .line_height(px(36.))
        .font_weight(FontWeight::BOLD)
        .child(title)
}

fn link(
    id: &'static str,
    text: SharedString,
    root: &Root,
    action: fn(&mut Root, &mut Context<Root>),
    accent: bool,
    cx: &mut Context<Root>,
) -> impl IntoElement {
    let hover = root.fades.value(id);
    let color = if accent {
        theme::mix(theme::accent(), theme::fg(), hover * 0.25)
    } else {
        theme::fade(theme::fg_3(), 0.6 + 0.4 * hover)
    };
    root.fades
        .pressable(div().id(id), id)
        .opacity(root.fades.dim(id))
        .text_size(px(13.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .cursor_pointer()
        .on_hover(root.fades.hover(id))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| action(this, cx)))
        .child(text)
}

fn icon_image(icon: AppIcon, size: f32, root: &Root) -> impl IntoElement {
    let variant = usize::from(size > ICON_SMALL);
    img(root.icon_images[icon_index(icon)][variant].clone())
        .size(px(size))
        .rounded(px(size * 0.22))
        .flex_none()
}

fn back(root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    let id = "settings-back";
    let hover = root.fades.value(id);
    div().flex().child(
        root.fades
            .pressable(div().id(id), id)
            .opacity(root.fades.dim(id))
            .flex()
            .items_center()
            .gap(px(2.))
            .cursor_pointer()
            .text_size(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme::mix(theme::accent(), theme::fg(), hover * 0.3))
            .on_hover(root.fades.hover(id))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.settings_go(Screen::Main, cx)))
            .child(
                svg()
                    .path("icons/back.svg")
                    .size(px(16.))
                    .text_color(theme::accent()),
            )
            .child(tr("Settings", "Настройки")),
    )
}

fn row_note(
    icon: &'static str,
    title: &'static str,
    note: &'static str,
    control: AnyElement,
) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .min_h(px(ROW + 8.))
        .px(px(INSET))
        .py(px(6.))
        .child(glyph(icon))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(name(title))
                .child(
                    div()
                        .text_size(px(12.5))
                        .line_height(px(16.))
                        .text_color(theme::fg_3())
                        .child(note),
                ),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}

fn zoom_control(root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let step = |id: &'static str, label: &'static str, delta: f32, cx: &mut Context<Root>| {
        let hover = root.fades.value(id);
        root.fades
            .pressable(div().id(id), id)
            .size(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .bg(theme::mix(theme::glass(), theme::glass_hover(), hover))
            .text_size(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme::fg())
            .on_hover(root.fades.hover(id))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.zoom_to(this.zoom + delta, window, cx)
            }))
            .child(label)
    };
    let value = format!("{}%", (root.zoom * 100.).round() as i32);
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(step("zoom-out", "\u{2212}", -0.1, cx))
        .child(
            root.fades
                .pressable(div().id("zoom-reset"), "zoom-reset")
                .min_w(px(48.))
                .flex()
                .justify_center()
                .cursor_pointer()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme::fg_2())
                .on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.zoom_to(1., window, cx)),
                )
                .child(value),
        )
        .child(step("zoom-in", "+", 0.1, cx))
        .into_any_element()
}

fn locked(control: AnyElement) -> AnyElement {
    div()
        .relative()
        .opacity(0.4)
        .child(control)
        .child(div().absolute().inset_0().occlude())
        .into_any_element()
}

fn main_screen(root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let s = &root.settings;
    let general = section(
        Some(tr("General", "Основные")),
        true,
        vec![
            row(
                "icons/set_language.svg",
                tr("Language", "Язык"),
                choice(
                    "set-lang",
                    &[(Lang::En, "English"), (Lang::Ru, "Русский")],
                    s.general.language,
                    root,
                    cx,
                    |s, v| s.general.language = v,
                ),
            ),
            row(
                "icons/set_tray.svg",
                tr("Close to tray", "Сворачивать в трей"),
                toggle("set-tray", s.general.close_to_tray, root, cx, |s, v| {
                    s.general.close_to_tray = v
                }),
            ),
            row(
                "icons/set_minimized.svg",
                tr("Start minimized", "Запускать свёрнутым"),
                toggle("set-min", s.general.start_minimized, root, cx, |s, v| {
                    s.general.start_minimized = v
                }),
            ),
            row(
                "icons/set_refresh.svg",
                tr("Check for updates", "Проверять обновления"),
                toggle(
                    "set-upd",
                    s.general.check_updates_on_startup,
                    root,
                    cx,
                    |s, v| s.general.check_updates_on_startup = v,
                ),
            ),
        ],
        None,
        root,
        cx,
    );
    let appearance = section(
        Some(tr("Appearance", "Оформление")),
        true,
        vec![
            row(
                "icons/set_theme.svg",
                tr("Theme", "Тема"),
                choice(
                    "set-theme",
                    &[
                        (Theme::Light, tr("Light", "Светлая")),
                        (Theme::Dark, tr("Dark", "Тёмная")),
                    ],
                    s.theme,
                    root,
                    cx,
                    |s, v| s.theme = v,
                ),
            ),
            nav_row(
                "set-icon",
                (
                    "icons/set_app_icon.svg",
                    tr("App icon", "Иконка приложения"),
                ),
                icon_image(s.app_icon, ICON_SMALL, root).into_any_element(),
                Screen::AppIcon,
                root,
                cx,
            ),
            row(
                "icons/search.svg",
                tr("Zoom", "Масштаб"),
                zoom_control(root, cx),
            ),
            row_note(
                "icons/set_blur.svg",
                tr("Blur", "Размытие"),
                tr(
                    "Turn off to ease the GPU load",
                    "Без него меньше нагрузка на GPU",
                ),
                toggle("set-blur", s.general.blur, root, cx, |s, v| {
                    s.general.blur = v
                }),
            ),
        ],
        None,
        root,
        cx,
    );
    let mut layout_rows = vec![row(
        "icons/grid.svg",
        tr("Content width", "Ширина контента"),
        choice(
            "set-content",
            &[
                (Content::Full, tr("Full", "Полная")),
                (Content::Limited, tr("Limited", "Своя")),
            ],
            s.content,
            root,
            cx,
            |s, v| s.content = v,
        ),
    )];
    if s.content == Content::Limited {
        layout_rows.push(row(
            "icons/set_side.svg",
            tr("Width, px", "Ширина, px"),
            super::field::field("set-content-width", &root.width_input, None, root, cx)
                .w(px(96.))
                .h(px(32.))
                .into_any_element(),
        ));
        layout_rows.push(row(
            "icons/set_buttons.svg",
            tr("Align top bar to content", "Верхняя панель по контенту"),
            toggle("set-content-bar", s.content_bar, root, cx, |s, v| {
                s.content_bar = v
            }),
        ));
    }
    layout_rows.push(nav_row(
        "set-top-bar",
        ("icons/set_buttons.svg", tr("Top bar", "Верхняя панель")),
        div().into_any_element(),
        Screen::TopBar,
        root,
        cx,
    ));
    layout_rows.push(nav_row(
        "set-dock-screen",
        ("icons/set_dock.svg", tr("Dock", "Док")),
        div().into_any_element(),
        Screen::Dock,
        root,
        cx,
    ));
    let layout = section(
        Some(tr("Layout", "Интерфейс")),
        true,
        layout_rows,
        None,
        root,
        cx,
    );
    let webview = crate::web::available();
    let drm = toggle(
        "set-drm",
        s.general.support_drm && webview,
        root,
        cx,
        |s, v| s.general.support_drm = v,
    );
    let more = section(
        Some(tr("Extras", "Дополнительно")),
        true,
        vec![
            nav_row(
                "set-discord",
                ("icons/set_discord.svg", "Discord"),
                div()
                    .child(if s.discord.enabled {
                        tr("On", "Вкл.")
                    } else {
                        tr("Off", "Выкл.")
                    })
                    .into_any_element(),
                Screen::Discord,
                root,
                cx,
            ),
            row_note(
                "icons/set_drm.svg",
                tr("Protected tracks (DRM)", "Защищённые треки (DRM)"),
                if webview {
                    tr(
                        "Official player, about 150 MB of memory",
                        "Официальный плеер, около 150 МБ памяти",
                    )
                } else {
                    tr("WebView2 is not installed", "WebView2 не установлен")
                },
                if webview { drm } else { locked(drm) },
            ),
            row_note(
                "icons/set_streamer.svg",
                tr("Streamer mode", "Режим стримера"),
                #[cfg(target_os = "macos")]
                tr(
                    "Hides track info in Now Playing and Discord. The window stays visible in captures.",
                    "Скрывает трек в «Сейчас играет» и Discord. Окно видно в записи экрана.",
                ),
                #[cfg(target_os = "windows")]
                tr(
                    "Hides the window from screen sharing",
                    "Скрывает окно при записи экрана",
                ),
                toggle("set-streamer", s.general.streamer_mode, root, cx, |s, v| {
                    s.general.streamer_mode = v
                }),
            ),
        ],
        None,
        root,
        cx,
    );
    let status: Option<SharedString> = match &root.updating {
        Updating::Checking => Some(tr("Checking\u{2026}", "Проверка\u{2026}").into()),
        Updating::Latest => Some(tr("You're up to date", "Установлена последняя версия").into()),
        Updating::Installing => Some(tr("Installing\u{2026}", "Установка\u{2026}").into()),
        Updating::Failed => Some(tr("Update failed", "Ошибка обновления").into()),
        _ => None,
    };
    let action: Option<SharedString> = match &root.updating {
        Updating::Available(update) => Some(
            format!(
                "{} {}",
                tr("Install update", "Установить обновление"),
                update.version
            )
            .into(),
        ),
        Updating::Checking | Updating::Installing => None,
        _ => Some(tr("Check for updates", "Проверить обновления").into()),
    };
    let footer = div()
        .pt(px(8.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .text_size(px(13.))
        .text_color(theme::fg_3())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    svg()
                        .path("icons/logo.svg")
                        .size(px(16.))
                        .text_color(theme::icon_hover()),
                )
                .child(format!("SoundCloud \u{212e} {}", crate::update::current())),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .children(status.map(|status| div().child(status)))
                .children(action.map(|action| {
                    link(
                        "set-check",
                        action,
                        root,
                        |this, cx| this.update_action(cx),
                        true,
                        cx,
                    )
                })),
        )
        .child(link(
            "set-author",
            "by aowshie".into(),
            root,
            |_, cx| cx.open_url("https://aowshie.cc/"),
            false,
            cx,
        ));
    div()
        .flex()
        .flex_col()
        .gap(px(22.))
        .child(large(tr("Settings", "Настройки")))
        .child(general)
        .child(appearance)
        .child(layout)
        .child(more)
        .child(footer)
        .into_any_element()
}

fn top_bar_screen(root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let t = &root.settings.titlebar;
    let mut placement = Vec::new();
    // macOS always shows its own window buttons.
    if !cfg!(target_os = "macos") {
        placement.push(row(
            "icons/set_buttons.svg",
            tr("Window buttons", "Кнопки окна"),
            choice(
                "set-buttons",
                &[(Buttons::Macos, "macOS"), (Buttons::Windows, "Windows")],
                t.window_buttons,
                root,
                cx,
                |s, v| s.titlebar.window_buttons = v,
            ),
        ));
    }
    placement.push(row(
        "icons/set_side.svg",
        tr("Buttons position", "Положение кнопок"),
        choice(
            "set-side",
            &[
                (Side::Left, tr("Left", "Слева")),
                (Side::Right, tr("Right", "Справа")),
            ],
            t.buttons_side,
            root,
            cx,
            |s, v| s.titlebar.buttons_side = v,
        ),
    ));
    placement.push(row(
        "icons/search.svg",
        tr("Search", "Поиск"),
        choice(
            "set-search",
            &[
                (SearchPlace::Center, tr("Center", "По центру")),
                (SearchPlace::Right, tr("Right", "Справа")),
            ],
            t.search,
            root,
            cx,
            |s, v| s.titlebar.search = v,
        ),
    ));
    let shown = vec![
        row(
            "icons/logo.svg",
            tr("Logo", "Логотип"),
            toggle("set-logo", t.show_logo, root, cx, |s, v| {
                s.titlebar.show_logo = v
            }),
        ),
        row(
            "icons/feed.svg",
            tr("Feed", "Лента"),
            toggle("set-feed", t.show_feed, root, cx, |s, v| {
                s.titlebar.show_feed = v
            }),
        ),
        row(
            "icons/heart.svg",
            tr("Likes", "Лайки"),
            toggle("set-likes", t.show_likes, root, cx, |s, v| {
                s.titlebar.show_likes = v
            }),
        ),
        row(
            "icons/library.svg",
            tr("Library", "Библиотека"),
            toggle("set-library", t.show_library, root, cx, |s, v| {
                s.titlebar.show_library = v
            }),
        ),
    ];
    div()
        .flex()
        .flex_col()
        .gap(px(22.))
        .child(large(tr("Top bar", "Верхняя панель")))
        .child(section(None, true, placement, None, root, cx))
        .child(section(
            Some(tr("Show", "Показывать")),
            true,
            shown,
            None,
            root,
            cx,
        ))
        .into_any_element()
}

type DockButton = (
    &'static str,
    &'static str,
    &'static str,
    bool,
    fn(&mut Settings, bool),
);

fn dock_screen(root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let s = &root.settings;
    let b = &s.dock_buttons;
    let mut look = vec![row(
        "icons/set_dock.svg",
        tr("Width", "Ширина"),
        choice(
            "set-dock",
            &[
                (Dock::Normal, tr("Normal", "Обычная")),
                (Dock::Wide, tr("Wide", "Полная")),
            ],
            s.dock,
            root,
            cx,
            |s, v| s.dock = v,
        ),
    )];
    if b.volume {
        look.push(row(
            "icons/speaker_body.svg",
            tr("Vertical volume", "Вертикальная громкость"),
            toggle(
                "set-volume-vertical",
                s.volume_vertical,
                root,
                cx,
                |s, v| s.volume_vertical = v,
            ),
        ));
    }
    // In the order they stand in the dock.
    let buttons: [DockButton; 9] = [
        (
            "dock-shuffle",
            "icons/shuffle.svg",
            tr("Shuffle", "Перемешивание"),
            b.shuffle,
            |s, v| s.dock_buttons.shuffle = v,
        ),
        (
            "dock-repeat",
            "icons/repeat.svg",
            tr("Repeat", "Повтор"),
            b.repeat,
            |s, v| s.dock_buttons.repeat = v,
        ),
        (
            "dock-volume",
            "icons/speaker.svg",
            tr("Volume", "Громкость"),
            b.volume,
            |s, v| s.dock_buttons.volume = v,
        ),
        (
            "dock-more",
            "icons/more.svg",
            tr("Track menu", "Меню трека"),
            b.more,
            |s, v| s.dock_buttons.more = v,
        ),
        (
            "dock-link",
            "icons/link.svg",
            tr("Copy link", "Копировать ссылку"),
            b.link,
            |s, v| s.dock_buttons.link = v,
        ),
        (
            "dock-equalizer",
            "icons/equalizer.svg",
            tr("Equalizer", "Эквалайзер"),
            b.equalizer,
            |s, v| s.dock_buttons.equalizer = v,
        ),
        (
            "dock-lyrics",
            "icons/lyrics.svg",
            tr("Lyrics", "Текст песни"),
            b.lyrics,
            |s, v| s.dock_buttons.lyrics = v,
        ),
        (
            "dock-queue",
            "icons/queue.svg",
            tr("Queue", "Очередь"),
            b.queue,
            |s, v| s.dock_buttons.queue = v,
        ),
        (
            "dock-like",
            "icons/heart.svg",
            tr("Like", "Лайк"),
            b.like,
            |s, v| s.dock_buttons.like = v,
        ),
    ];
    let rows = buttons
        .into_iter()
        .map(|(id, icon, title, on, change)| row(icon, title, toggle(id, on, root, cx, change)))
        .collect();
    div()
        .flex()
        .flex_col()
        .gap(px(22.))
        .child(large(tr("Dock", "Док")))
        .child(section(None, true, look, None, root, cx))
        .child(section(
            Some(tr("Buttons", "Кнопки")),
            true,
            rows,
            Some(tr(
                "Shortcuts of hidden buttons keep working.",
                "Горячие клавиши скрытых кнопок продолжают работать.",
            )),
            root,
            cx,
        ))
        .into_any_element()
}

fn icon_screen(root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let current = root.settings.app_icon;
    let tiles = ICONS.iter().enumerate().map(|(index, &icon)| {
        let id = SharedString::from(format!("app-icon-{index}"));
        let hover = root.fades.value(&id);
        let target = if icon == current { 1. } else { 0. };
        let pick_key = format!("app-icon-pick-{index}");
        root.fades
            .tween(pick_key.clone(), target, Duration::from_millis(240), target);
        let picked = root.fades.value_or(&pick_key, target);
        root.fades
            .pressable(div().id(id.clone()), &id)
            .flex_none()
            .size(px(APP_ICON))
            .p(px(3.))
            .rounded(px(APP_ICON * 0.27))
            .border_2()
            .border_color(theme::mix(
                theme::fade(theme::fg(), 0.),
                theme::fg(),
                picked.max(hover * 0.25),
            ))
            .cursor_pointer()
            .opacity(root.fades.dim(&id))
            .on_hover(root.fades.hover(id.clone()))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.settings.app_icon = icon;
                this.save_settings(cx);
            }))
            .child(icon_image(icon, APP_ICON - 10., root))
    });
    div()
        .flex()
        .flex_col()
        .gap(px(22.))
        .child(large(tr("App icon", "Иконка приложения")))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .px(px(INSET))
                .child(div().flex().justify_between().children(tiles))
                .child(
                    div()
                        .text_size(px(12.5))
                        .line_height(px(17.))
                        .text_color(theme::fg_3())
                        .child(tr(
                            "Used for the window, the taskbar and the tray.",
                            "Используется для окна, панели задач и трея.",
                        )),
                ),
        )
        .into_any_element()
}

const APP_ICON: f32 = 70.;

static PAUSED_AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

const TIP: f32 = 230.;

fn hint(id: &'static str, text: &'static str, root: &Root) -> AnyElement {
    let shown = root.fades.value(id);
    div()
        .id(id)
        .relative()
        .flex_none()
        .size(px(14.))
        .rounded_full()
        .cursor_default()
        .bg(gpui::rgb(0x4e5058))
        .on_hover(root.fades.hover(id))
        .child(
            svg()
                .path("icons/hint.svg")
                .size(px(14.))
                .text_color(gpui::rgb(0xdbdee1)),
        )
        .when(shown > 0.01, |el| {
            el.child(
                gpui::deferred(
                    div()
                        .absolute()
                        .bottom(px(16. + 4. * shown))
                        .left(px(7. - TIP / 2.))
                        .justify_center()
                        .w(px(TIP))
                        .flex()
                        .opacity(shown)
                        .child(
                            div()
                                .px(px(10.))
                                .py(px(7.))
                                .rounded(px(8.))
                                .bg(gpui::rgb(0x111214))
                                .border_1()
                                .border_color(gpui::rgba(0xffffff14))
                                .shadow(vec![gpui::BoxShadow {
                                    color: gpui::hsla(0., 0., 0., 0.35),
                                    offset: gpui::point(px(0.), px(4.)),
                                    blur_radius: px(12.),
                                    spread_radius: px(0.),
                                    inset: false,
                                }])
                                .text_size(px(13.))
                                .line_height(px(18.))
                                .text_center()
                                .text_color(gpui::rgb(0xdbdee1))
                                .child(text),
                        ),
                )
                .with_priority(2),
            )
        })
        .into_any_element()
}

fn preview(root: &Root) -> AnyElement {
    let track = root.now.as_ref().and_then(|now| now.queue.get(now.index));
    let paused = !root.status.playing;
    if let Ok(mut at) = PAUSED_AT.lock() {
        if paused {
            at.get_or_insert_with(std::time::Instant::now);
        } else {
            *at = None;
        }
    }
    let duration = if root.status.duration_ms > 0 {
        root.status.duration_ms
    } else {
        track.map_or(0, |track| track.duration_ms)
    };
    let presence = track.and_then(|track| {
        crate::discord::build(
            &root.settings.discord,
            track,
            root.status.playing,
            root.status.position_ms,
            duration,
            root.discord_lyric().as_deref(),
        )
    });
    let card = div()
        .flex_none()
        .rounded(px(16.))
        .overflow_hidden()
        .bg(gpui::rgb(0x2b2d31))
        .text_color(gpui::rgb(0xdbdee1))
        .flex()
        .flex_col();
    let (Some(track), Some(presence)) = (track, presence) else {
        return card
            .items_center()
            .px(px(16.))
            .py(px(18.))
            .text_size(px(13.))
            .text_color(gpui::rgb(0x949ba4))
            .child(if track.is_some() {
                tr("Activity is hidden right now", "Сейчас статус скрыт")
            } else {
                tr(
                    "Play a track to see the preview",
                    "Включите трек, чтобы увидеть превью",
                )
            })
            .into_any_element();
    };
    let status_line = match presence.status {
        StatusText::Name => "SoundCloud".to_owned(),
        StatusText::State => presence.state.clone(),
        StatusText::Details => presence.details.clone(),
    };
    let note = |color: u32, size: f32| {
        svg()
            .path("icons/note.svg")
            .size(px(size))
            .flex_none()
            .text_color(gpui::rgb(color))
    };
    let member = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .py(px(10.))
        .border_b_1()
        .border_color(gpui::rgb(0x3f4147))
        .child(
            div()
                .flex_none()
                .size(px(32.))
                .rounded_full()
                .bg(gpui::rgb(0x4e5058)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(18.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(gpui::rgb(0xf2f3f5))
                        .child(tr("You", "Вы")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(gpui::rgb(0xb5bac1))
                        .child(note(0x23a55a, 12.))
                        .child(div().min_w_0().truncate().child(status_line))
                        .when(paused && presence.status == StatusText::State, |el| {
                            el.child(hint(
                                "hint-artist",
                                tr(
                                    "On pause the second line is the time, so it shows here instead of the artist.",
                                    "На паузе вторая строка — время, поэтому здесь оно вместо артиста.",
                                ),
                                root,
                            ))
                        }),
                ),
        );
    let time = |text: String| {
        div()
            .flex_none()
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(gpui::rgb(0xb5bac1))
            .child(text)
    };
    let position = root.status.position_ms.min(duration);
    let timer: Option<AnyElement> = match (presence.start_ms, presence.end_ms) {
        (Some(_), Some(_)) if duration > 0 => Some(
            div()
                .mt(px(6.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(time(crate::discord::clock(position)))
                .child(
                    div()
                        .flex_1()
                        .h(px(4.))
                        .rounded(px(2.))
                        .bg(gpui::rgb(0x4e5058))
                        .child(
                            div()
                                .h_full()
                                .rounded(px(2.))
                                .w(gpui::relative(position as f32 / duration as f32))
                                .bg(gpui::rgb(0xf2f3f5)),
                        ),
                )
                .child(time(crate::discord::clock(duration)))
                .into_any_element(),
        ),
        (Some(_), None) => Some(
            div()
                .mt(px(2.))
                .child(time(crate::discord::clock(root.status.position_ms)))
                .into_any_element(),
        ),
        _ if paused => {
            let since = PAUSED_AT
                .lock()
                .ok()
                .and_then(|at| *at)
                .map_or(0, |at| at.elapsed().as_millis() as u64);
            Some(
                div()
                    .mt(px(2.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(gpui::rgb(0x23a55a))
                    .child(note(0x23a55a, 12.))
                    .child(crate::discord::clock(since))
                    .child(hint(
                        "hint-timer",
                        tr(
                            "Discord draws this timer itself. The app can\u{2019}t hide it.",
                            "Этот таймер рисует сам Discord, приложение не может его убрать.",
                        ),
                        root,
                    ))
                    .into_any_element(),
            )
        }
        _ => None,
    };
    let activity = div()
        .p(px(12.))
        .child(
            div()
                .mb(px(10.))
                .text_size(px(13.))
                .line_height(px(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!("{} SoundCloud", tr("Listening to", "Слушает"))),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(artwork(root.image(track.artwork.as_ref(), 64.), 64., 8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(14.))
                                .line_height(px(18.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(gpui::rgb(0xf2f3f5))
                                .child(presence.details.clone()),
                        )
                        .when(!presence.state.is_empty(), |el| {
                            el.child(
                                div()
                                    .truncate()
                                    .text_size(px(13.))
                                    .line_height(px(17.))
                                    .text_color(gpui::rgb(0xb5bac1))
                                    .child(presence.state.clone()),
                            )
                        })
                        .children(timer),
                ),
        );
    card.child(member).child(activity).into_any_element()
}

fn discord_screen(root: &Root, cx: &mut Context<Root>) -> AnyElement {
    let d = &root.settings.discord;
    let mut screen = div()
        .flex()
        .flex_col()
        .gap(px(22.))
        .child(large("Discord"))
        .child(section(
            None,
            true,
            vec![row(
                "icons/set_discord.svg",
                tr("Show activity", "Показывать активность"),
                toggle("rpc-on", d.enabled, root, cx, |s, v| s.discord.enabled = v),
            )],
            Some(tr(
                "Activity status in your Discord profile",
                "Статус активности в профиле Discord",
            )),
            root,
            cx,
        ));
    if !d.enabled {
        return screen.into_any_element();
    }
    screen = screen
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .pb(px(8.))
                        .px(px(INSET))
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::fg_3())
                        .child(tr("Preview", "Превью")),
                )
                .child(preview(root)),
        )
        .child(section(
            Some(tr("Text", "Текст")),
            false,
            vec![
                stacked(
                    tr("First line", "Первая строка"),
                    super::field::field("rpc-details", &root.rpc_details, None, root, cx)
                        .w_full()
                        .into_any_element(),
                ),
                stacked(
                    tr("Second line", "Вторая строка"),
                    super::field::field("rpc-state", &root.rpc_state, None, root, cx)
                        .w_full()
                        .into_any_element(),
                ),
            ],
            Some(tr(
                "Variables: {title}, {artist}.",
                "Переменные: {title}, {artist}.",
            )),
            root,
            cx,
        ))
        .child(section(
            Some(tr("Display", "Отображение")),
            false,
            vec![
                stacked(
                    tr("Time", "Время"),
                    choice(
                        "rpc-timer",
                        &[
                            (Timer::Remaining, tr("Progress", "Прогресс")),
                            (Timer::Elapsed, tr("Elapsed", "Прошло")),
                            (Timer::Off, tr("Off", "Выкл.")),
                        ],
                        d.timer,
                        root,
                        cx,
                        |s, v| s.discord.timer = v,
                    ),
                ),
                stacked(
                    tr("When paused", "На паузе"),
                    choice(
                        "rpc-pause",
                        &[
                            (OnPause::Show, tr("Show", "Показывать")),
                            (OnPause::Hide, tr("Hide", "Скрывать")),
                        ],
                        if d.on_pause == OnPause::Keep {
                            OnPause::Show
                        } else {
                            d.on_pause
                        },
                        root,
                        cx,
                        |s, v| s.discord.on_pause = v,
                    ),
                ),
                stacked(
                    tr("In member list", "В списке участников"),
                    choice(
                        "rpc-status",
                        &[
                            (StatusText::Name, tr("App", "Приложение")),
                            (StatusText::State, tr("Artist", "Артист")),
                            (StatusText::Details, tr("Track", "Трек")),
                        ],
                        d.status_text,
                        root,
                        cx,
                        |s, v| s.discord.status_text = v,
                    ),
                ),
            ],
            None,
            root,
            cx,
        ))
        .child(section(
            None,
            false,
            vec![row(
                "icons/lyrics.svg",
                tr("Lyrics in member list", "Текст песни в списке участников"),
                toggle("rpc-lyrics", d.lyrics, root, cx, |s, v| {
                    s.discord.lyrics = v
                }),
            )],
            Some(tr(
                "Shows the line being sung while synced lyrics play; otherwise, the choice above. \
                 Discord takes an update about every 4 seconds, so quick lines are skipped. \
                 Track names are sent to lyrics services.",
                "Показывает строку, которую сейчас поют, если у трека есть синхронизированный \
                 текст; иначе то, что выбрано выше. Discord принимает обновление примерно раз в \
                 4 секунды, поэтому быстрые строки пропускаются. Названия треков уходят в \
                 сервисы текстов.",
            )),
            root,
            cx,
        ));
    screen.into_any_element()
}

const NAV_TOP: f32 = 56.;
#[cfg(target_os = "macos")]
const DISPLAY: &str = ".SystemUIFont";
#[cfg(not(target_os = "macos"))]
const DISPLAY: &str = "Segoe UI Variable Display";
const RADIUS: f32 = 8.;
const MARGIN: f32 = 6.;
const NAV: f32 = 40.;

fn title(screen: Screen) -> &'static str {
    match screen {
        Screen::Main => tr("Settings", "Настройки"),
        Screen::Discord => "Discord",
        Screen::AppIcon => tr("App icon", "Иконка приложения"),
        Screen::TopBar => tr("Top bar", "Верхняя панель"),
        Screen::Dock => tr("Dock", "Док"),
    }
}

pub fn panel(root: &Root, cx: &mut Context<Root>) -> impl IntoElement {
    let screen = root.settings_screen;
    let shown = root.fades.value_or("settings-screen", 1.);
    let direction = if screen == Screen::Main { -1. } else { 1. };
    let body = match screen {
        Screen::Main => main_screen(root, cx),
        Screen::Discord => discord_screen(root, cx),
        Screen::AppIcon => icon_screen(root, cx),
        Screen::TopBar => top_bar_screen(root, cx),
        Screen::Dock => dock_screen(root, cx),
    };
    let offset = -f32::from(root.settings_scroll.handle.offset().y);
    let scrolled = if offset > 24. { 1. } else { 0. };
    root.fades.glide(
        "settings-nav",
        scrolled,
        Duration::from_millis(220),
        scrolled,
    );
    let nav_shown = root.fades.value_or("settings-nav", scrolled);
    let sub = screen != Screen::Main;
    let top = NAV_TOP - MARGIN;
    let solid = theme::pick(gpui::rgba(0x161618ff), gpui::rgba(0xf4f4f6ff));
    let shade_height = top + NAV + 24.;
    let nav = div()
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(shade_height))
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded_t(px(RADIUS))
                .opacity(nav_shown)
                .bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(
                        theme::fade(solid, 0.92),
                        (top + NAV * 0.6) / shade_height,
                    ),
                    gpui::linear_color_stop(theme::fade(solid, 0.), 1.),
                )),
        )
        .child(
            div()
                .absolute()
                .top(px(top))
                .left(px(18.))
                .right(px(18.))
                .h(px(NAV))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .px(px(96.))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(15.))
                                .font_weight(FontWeight::BOLD)
                                .mt(px(6. * (1. - nav_shown)))
                                .opacity(nav_shown)
                                .child(title(screen)),
                        ),
                )
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .flex()
                        .items_center()
                        .when(sub, |el| el.child(back(root, cx))),
                ),
        );
    div()
        .id("settings-panel")
        .occlude()
        .relative()
        .size_full()
        .rounded(px(RADIUS))
        .bg(theme::fade(
            theme::mix(theme::bg(), theme::card(), 0.4),
            0.97,
        ))
        .border_1()
        .border_color(theme::stroke())
        .shadow(vec![gpui::BoxShadow {
            color: gpui::hsla(0., 0., 0., 0.3),
            offset: gpui::point(px(0.), px(12.)),
            blur_radius: px(36.),
            spread_radius: px(0.),
            inset: false,
        }])
        .child(
            div()
                .id("settings-scroll")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&root.settings_scroll.handle)
                .child(
                    div()
                        .pt(px(top + if sub { NAV + 4. } else { 2. }))
                        .pb(px(28.))
                        .px(px(8.))
                        .child(
                            div()
                                .opacity(shown)
                                .ml(px((1. - shown) * 40. * direction))
                                .child(body),
                        ),
                ),
        )
        .child(root.settings_scroll.driver())
        .child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .right_0()
                .h(px(28.))
                .rounded_b(px(RADIUS))
                .bg(gpui::linear_gradient(
                    0.,
                    gpui::linear_color_stop(theme::fade(solid, 0.85), 0.),
                    gpui::linear_color_stop(theme::fade(solid, 0.), 1.),
                )),
        )
        .child(nav)
}

pub fn overlay(root: &Root, amount: f32, cx: &mut Context<Root>) -> impl IntoElement {
    div()
        .absolute()
        .top(px(MARGIN))
        .bottom(px(MARGIN))
        .right(px(MARGIN - (1. - amount) * (WIDTH + 48.)))
        .w(px(WIDTH))
        .opacity(amount)
        .child(panel(root, cx))
}

pub fn animate(root: &Root) {
    root.fades.jump("settings-screen", 0.);
    root.fades.glide("settings-screen", 1., SLIDE, 0.);
}
