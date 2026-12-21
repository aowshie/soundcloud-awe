use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{Rgba, rgb, rgba};

static LIGHT: AtomicBool = AtomicBool::new(false);

pub fn set_light(light: bool) {
    LIGHT.store(light, Ordering::Relaxed);
}

pub fn is_light() -> bool {
    LIGHT.load(Ordering::Relaxed)
}

static GLASS: AtomicBool = AtomicBool::new(true);

pub fn set_glass(glass: bool) {
    GLASS.store(glass, Ordering::Relaxed);
}

pub fn is_glass() -> bool {
    GLASS.load(Ordering::Relaxed)
}

pub fn solid(color: Rgba) -> Rgba {
    let base = bg();
    let a = color.a.clamp(0., 1.);
    Rgba {
        r: base.r + (color.r - base.r) * a,
        g: base.g + (color.g - base.g) * a,
        b: base.b + (color.b - base.b) * a,
        a: 1.,
    }
}

pub fn pick(dark: Rgba, light: Rgba) -> Rgba {
    if is_light() { light } else { dark }
}

pub const EDGE: f32 = 24.;

#[cfg(target_os = "macos")]
pub const FONT: &str = ".SystemUIFont";
#[cfg(not(target_os = "macos"))]
pub const FONT: &str = "Segoe UI Variable Text";
pub const ICON_FONT: &str = "Segoe Fluent Icons";

pub fn bg() -> Rgba {
    pick(rgb(0x121212), rgb(0xf5f5f7))
}

pub fn glass() -> Rgba {
    pick(rgba(0xffffff12), rgba(0x0000000d))
}

pub fn glass_hover() -> Rgba {
    pick(rgba(0xffffff1c), rgba(0x00000017))
}

pub fn glass_active() -> Rgba {
    pick(rgba(0xffffff26), rgba(0x00000021))
}

pub fn stroke() -> Rgba {
    pick(rgba(0xffffff1a), rgba(0x0000001a))
}

pub fn fg() -> Rgba {
    pick(rgba(0xffffffeb), rgba(0x000000e0))
}

pub fn fg_2() -> Rgba {
    pick(rgba(0xebebf599), rgba(0x3c3c4399))
}

pub fn fg_3() -> Rgba {
    pick(rgba(0xebebf55c), rgba(0x3c3c4366))
}

pub fn accent() -> Rgba {
    pick(rgb(0xf5f5f7), rgb(0x1c1c1e))
}

pub fn on_accent() -> Rgba {
    pick(rgb(0x1c1c1e), rgb(0xffffff))
}

pub fn card() -> Rgba {
    pick(rgb(0x2c2c2e), rgb(0xe5e5ea))
}

pub fn close_hover() -> Rgba {
    rgb(0xc42b1c)
}

pub fn selection() -> Rgba {
    pick(rgba(0x0a84ff66), rgba(0x007aff40))
}

pub fn popover() -> Rgba {
    pick(rgb(0x323236), rgb(0xffffff))
}

pub fn player() -> Rgba {
    pick(rgba(0x28282a99), rgba(0xffffffb3))
}

pub fn track() -> Rgba {
    pick(rgba(0xffffff26), rgba(0x00000021))
}

pub fn track_fill() -> Rgba {
    pick(rgba(0xffffffcc), rgba(0x000000b3))
}

pub fn shade(alpha: f32) -> Rgba {
    Rgba { a: alpha, ..bg() }
}

pub fn icon() -> Rgba {
    pick(rgba(0xffffff99), rgba(0x00000099))
}

pub fn icon_hover() -> Rgba {
    pick(rgb(0xffffff), rgb(0x000000))
}

pub fn player_hover() -> Rgba {
    pick(rgba(0x38383ab3), rgba(0xffffffe6))
}

pub fn clear() -> Rgba {
    pick(rgba(0xffffff00), rgba(0x00000000))
}

pub fn mix(from: Rgba, to: Rgba, amount: f32) -> Rgba {
    let t = amount.clamp(0., 1.);
    Rgba {
        r: from.r + (to.r - from.r) * t,
        g: from.g + (to.g - from.g) * t,
        b: from.b + (to.b - from.b) * t,
        a: from.a + (to.a - from.a) * t,
    }
}

pub fn fade(color: Rgba, opacity: f32) -> Rgba {
    Rgba {
        a: color.a * opacity.clamp(0., 1.),
        ..color
    }
}
