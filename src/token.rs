use crate::api::{valid_cookie, valid_token};

const SERVICE: &str = "SoundCloud GPUI";
const USER: &str = "session";
const COOKIE: &str = "datadome";

fn read_session(value: keyring::Result<String>) -> Result<Option<String>, ()> {
    match value {
        Ok(token) if valid_token(&token) => Ok(Some(token)),
        Err(keyring::Error::NoEntry) => Ok(None),
        _ => Err(()),
    }
}

fn keyring_session() -> Result<Option<String>, ()> {
    read_session(keyring::Entry::new(SERVICE, USER).and_then(|entry| entry.get_password()))
}

fn delete_legacy() -> bool {
    matches!(
        keyring::Entry::new(SERVICE, USER).and_then(|entry| entry.delete_credential()),
        Ok(()) | Err(keyring::Error::NoEntry)
    )
}

#[cfg(windows)]
mod local {
    use super::*;
    use crate::storage;
    use std::path::Path;

    const LIMIT: u64 = 16 * 1024;
    const NAME: &str = "session.dat";
    // Serialize migration with explicit account changes, including delayed startup reads.
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn read(path: &Path) -> Result<Option<String>, ()> {
        let Some(bytes) = storage::read(path, LIMIT).map_err(|_| ())? else {
            return Ok(None);
        };
        let token = String::from_utf8(bytes).map_err(|_| ())?;
        valid_token(&token).then_some(Some(token)).ok_or(())
    }

    fn write(path: &Path, token: &str) -> Result<(), ()> {
        if !valid_token(token) {
            return Err(());
        }
        let tmp = storage::stage(path, token.as_bytes()).map_err(|_| ())?;
        if read(tmp.path())?.as_deref() != Some(token) {
            return Err(());
        }
        tmp.persist(path).map_err(|_| ())?;
        Ok(())
    }

    fn migrate(
        path: &Path,
        legacy: impl FnOnce() -> Result<Option<String>, ()>,
        remove: impl FnOnce() -> bool,
    ) -> Result<Option<String>, ()> {
        // A damaged or locked file is not permission to restore a stale account.
        if let Some(token) = read(path)? {
            return Ok(Some(token));
        }
        let token = legacy()?;
        if let Some(value) = &token
            && write(path, value).is_ok()
        {
            remove();
        }
        Ok(token)
    }

    pub(super) fn restore() -> Result<Option<String>, ()> {
        let _guard = LOCK.lock().map_err(|_| ())?;
        let Ok(path) = storage::path(NAME) else {
            return keyring_session();
        };
        migrate(&path, keyring_session, delete_legacy)
    }

    // Integration tests must never migrate the user's live Credential Manager entry.
    #[cfg(test)]
    pub(super) fn peek() -> Result<Option<String>, ()> {
        let path = storage::path(NAME).map_err(|_| ())?;
        match read(&path)? {
            Some(token) => Ok(Some(token)),
            None => keyring_session(),
        }
    }

    pub(super) fn save(token: &str) -> bool {
        let Ok(_guard) = LOCK.lock() else {
            return false;
        };
        let Ok(path) = storage::path(NAME) else {
            return false;
        };
        if write(&path, token).is_err() {
            return false;
        }
        delete_legacy();
        true
    }

    pub(super) fn forget() -> bool {
        let Ok(_guard) = LOCK.lock() else {
            return false;
        };
        let removed = delete_legacy();
        storage::path(NAME)
            .and_then(|path| storage::remove(&path))
            .is_ok()
            && removed
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn migration_verifies_protection_and_does_not_resurrect_old_account() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join(NAME);
            let value = "2-123456-7890-AbCdEf";
            let mut removed = false;
            let saved = migrate(
                &path,
                || Ok(Some(value.into())),
                || {
                    assert_eq!(read(&path).unwrap().as_deref(), Some(value));
                    removed = true;
                    true
                },
            )
            .unwrap();
            assert!(removed);
            assert_eq!(saved.as_deref(), Some(value));
            assert!(
                !std::fs::read(&path)
                    .unwrap()
                    .windows(value.len())
                    .any(|w| w == value.as_bytes())
            );
            assert_eq!(migrate(&path, || panic!(), || panic!()).unwrap(), saved);
            write(&path, "2-other-user").unwrap();
            assert_eq!(read(&path).unwrap().as_deref(), Some("2-other-user"));
            std::fs::write(&path, b"corrupt").unwrap();
            assert!(migrate(&path, || panic!(), || panic!()).is_err());
            assert_eq!(std::fs::read(&path).unwrap(), b"corrupt");
            storage::remove(&path).unwrap();
            assert_eq!(read(&path).unwrap(), None);
        }

        #[test]
        fn another_process_can_restore_a_protected_session() {
            const CHILD: &str = "SCAWE_TEST_RESTORE";
            const VALUE: &str = "2-local-test-user";
            if let Some(path) = std::env::var_os(CHILD) {
                assert_eq!(read(Path::new(&path)).unwrap().as_deref(), Some(VALUE));
                return;
            }
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join(NAME);
            write(&path, VALUE).unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .env(CHILD, &path)
                .args([
                    "--exact",
                    "token::local::tests::another_process_can_restore_a_protected_session",
                ])
                .status()
                .unwrap();
            assert!(status.success());
        }

        #[test]
        fn failed_migration_preserves_existing_login() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join(NAME);
            let result = migrate(
                &path,
                || {
                    std::fs::create_dir(&path).unwrap();
                    Ok(Some("2-test-user".into()))
                },
                || panic!("must preserve legacy entry"),
            );
            assert_eq!(result.unwrap().as_deref(), Some("2-test-user"));
        }
    }
}

#[cfg(windows)]
pub fn restore() -> Result<Option<String>, ()> {
    local::restore()
}

pub fn load() -> Option<String> {
    #[cfg(all(windows, not(test)))]
    let result = restore();
    #[cfg(all(windows, test))]
    let result = local::peek();
    #[cfg(target_os = "macos")]
    let result = keyring_session();
    result.ok().flatten()
}

#[cfg(target_os = "windows")]
pub async fn retry_restore(
    mut attempt: impl AsyncFnMut(u64) -> Result<Option<String>, ()>,
) -> Result<Option<String>, ()> {
    let mut last = Ok(None);
    for delay in [1, 3, 6] {
        last = attempt(delay).await;
        if matches!(last, Ok(Some(_))) {
            break;
        }
    }
    last
}

pub fn save(token: &str) {
    #[cfg(windows)]
    let saved = local::save(token);
    #[cfg(target_os = "macos")]
    let saved = keyring::Entry::new(SERVICE, USER)
        .and_then(|entry| {
            entry.set_password(token)?;
            entry.get_password()
        })
        .is_ok_and(|value| value == token);
    if !saved {
        crate::native::warn(
            "Could not save this account. After restarting, you may need to sign in again or see the previous account.",
            "Не удалось сохранить вход. При перезапуске может открыться прежний аккаунт или потребоваться повторный вход.",
        );
    }
}

pub fn forget() {
    #[cfg(windows)]
    let removed = local::forget();
    #[cfg(target_os = "macos")]
    let removed = delete_legacy();
    forget_cookie();
    if !removed {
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

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    use std::task::{Context, Poll, Waker};

    fn simulate(values: Vec<keyring::Result<String>>) -> Result<Option<String>, ()> {
        let mut values = values.into_iter();
        let mut task = std::pin::pin!(retry_restore(async |_| {
            read_session(values.next().expect("unexpected extra read"))
        }));
        let Poll::Ready(result) = task.as_mut().poll(&mut Context::from_waker(Waker::noop()))
        else {
            panic!("mock reads should be immediate");
        };
        result
    }

    #[test]
    fn recovers_after_windows_logon_without_extra_reads() {
        let token = "2-123456-7890-AbCdEf".to_owned();
        let busy = keyring::Error::NoStorageAccess(Box::new(std::io::Error::other("busy")));
        assert_eq!(
            simulate(vec![Err(busy), Ok(token.clone())]),
            Ok(Some(token.clone()))
        );
        assert_eq!(
            simulate(vec![Err(keyring::Error::NoEntry), Ok(token.clone())]),
            Ok(Some(token))
        );
    }

    #[test]
    fn missing_session_is_distinct_from_unreadable_storage() {
        assert_eq!(
            simulate((0..3).map(|_| Err(keyring::Error::NoEntry)).collect()),
            Ok(None)
        );
        assert!(
            simulate(
                (0..3)
                    .map(|_| Err(keyring::Error::BadEncoding(vec![])))
                    .collect()
            )
            .is_err()
        );
        assert!(read_session(Ok("invalid token".into())).is_err());
    }
}
