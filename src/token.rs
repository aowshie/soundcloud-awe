use crate::api::{valid_cookie, valid_token};

const SERVICE: &str = "SoundCloud GPUI";
const USER: &str = "session";
const COOKIE: &str = "datadome";

pub fn load() -> Option<String> {
    let token = keyring::Entry::new(SERVICE, USER)
        .ok()?
        .get_password()
        .ok()?;
    valid_token(&token).then_some(token)
}

pub fn save(token: &str) {
    if let Ok(entry) = keyring::Entry::new(SERVICE, USER) {
        let _ = entry.set_password(token);
    }
}

pub fn forget() {
    if !matches!(
        keyring::Entry::new(SERVICE, USER).and_then(|entry| entry.delete_credential()),
        Ok(()) | Err(keyring::Error::NoEntry)
    ) {
        crate::native::warn(
            "Could not remove the saved sign-in. It may return on restart.",
            "Не удалось удалить данные входа. После перезапуска аккаунт может восстановиться.",
        );
    }
}

pub fn load_cookie() -> Option<String> {
    let cookie = keyring::Entry::new(SERVICE, COOKIE)
        .ok()?
        .get_password()
        .ok()?;
    valid_cookie(&cookie).then_some(cookie)
}

pub fn forget_cookie() {
    if let Ok(entry) = keyring::Entry::new(SERVICE, COOKIE) {
        let _ = entry.delete_credential();
    }
}

pub fn save_cookie(cookie: &str) {
    if let Ok(entry) = keyring::Entry::new(SERVICE, COOKIE) {
        let _ = entry.set_password(cookie);
    }
}
