use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::i18n::tr;
use crate::settings::Settings;

pub enum Action {
    Show,
    Settings,
    Streamer,
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
    streamer: CheckMenuItem,
}

fn menu(settings: &Settings) -> (Menu, CheckMenuItem) {
    let menu = Menu::new();
    let streamer = CheckMenuItem::with_id(
        "streamer",
        #[cfg(target_os = "macos")]
        tr("Hide track in Now Playing and Discord"),
        #[cfg(target_os = "windows")]
        tr("Streamer mode"),
        true,
        settings.general.streamer_mode,
        None,
    );
    let _ = menu.append_items(&[
        &MenuItem::with_id("show", tr("Show"), true, None),
        &MenuItem::with_id("settings", tr("Settings"), true, None),
        &streamer,
        &PredefinedMenuItem::separator(),
        &MenuItem::with_id("quit", tr("Quit"), true, None),
    ]);
    (menu, streamer)
}

fn image(settings: &Settings) -> Option<Icon> {
    let (pixels, width, height) = crate::native::rgba(settings.app_icon, 32)?;
    Icon::from_rgba(pixels, width, height).ok()
}

impl Tray {
    pub fn new(settings: &Settings) -> Option<Self> {
        let (menu, streamer) = menu(settings);
        let mut builder = TrayIconBuilder::new()
            .with_tooltip("SoundCloud")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false);
        if let Some(icon) = image(settings) {
            builder = builder.with_icon(icon);
        }
        Some(Self {
            icon: builder.build().ok()?,
            streamer,
        })
    }

    pub fn refresh(&mut self, settings: &Settings) {
        let (menu, streamer) = menu(settings);
        self.icon.set_menu(Some(Box::new(menu)));
        self.streamer = streamer;
        let _ = self.icon.set_icon(image(settings));
    }

    pub fn poll(&self) -> Vec<Action> {
        let mut actions = Vec::new();
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                actions.push(Action::Show);
            }
        }
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            actions.push(match event.id.as_ref() {
                "show" => Action::Show,
                "settings" => Action::Settings,
                "streamer" => Action::Streamer,
                "quit" => Action::Quit,
                _ => continue,
            });
        }
        let _ = &self.streamer;
        actions
    }
}
