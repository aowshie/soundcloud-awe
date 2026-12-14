//! Account snapshots contain display data only. Authenticate before parsing so
//! another account (or a modified file) cannot supply library items or URLs.
use super::{Context, Library, LibraryView, Root, Session};
use crate::storage;
use hmac::Mac;
use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE: &str = "account-v1.dat";
const MAX_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub(super) struct Snapshot {
    pub library: Library,
    pub view: LibraryView,
}

impl Snapshot {
    pub fn read(session: &Session) -> Option<Self> {
        Self::read_from(&storage::path(FILE).ok()?, session)
    }

    fn read_from(path: &Path, session: &Session) -> Option<Self> {
        let mut mac = session.cache_mac()?;
        let bytes = storage::read(path, MAX_BYTES).ok()??;
        let (tag, data) = bytes.split_at_checked(32)?;
        mac.update(data);
        mac.verify_slice(tag).ok()?;
        let snapshot: Self = serde_json::from_slice(data).ok()?;
        let id = snapshot.library.account.as_ref()?.id;
        (snapshot.library.user_id == Some(id)).then_some(snapshot)
    }

    fn stage(&self, path: &Path, session: &Session) -> Option<tempfile::NamedTempFile> {
        let mut mac = session.cache_mac()?;
        let mut bytes = vec![0; 32];
        serde_json::to_writer(&mut bytes, self).ok()?;
        if bytes.len() as u64 > MAX_BYTES - 4096 {
            return None;
        }
        mac.update(&bytes[32..]);
        bytes[..32].copy_from_slice(&mac.finalize().into_bytes());
        storage::stage(path, &bytes).ok()
    }
}

pub(super) fn clear() {
    if storage::path(FILE)
        .and_then(|path| storage::remove(&path))
        .is_err()
    {
        crate::native::warn(
            "Could not remove the account cache.",
            "Не удалось удалить кэш аккаунта.",
        );
    }
}

impl Root {
    pub(super) fn cache_account(&mut self, cx: &mut Context<Self>) {
        if self.library.account.is_none() || self.pending_login.is_some() {
            return;
        }
        let Ok(path) = storage::path(FILE) else {
            return;
        };
        let snapshot = Snapshot {
            library: self.library.clone(),
            view: self.library_view.clone(),
        };
        let session = self.session.clone();
        self.cache_revision = self.cache_revision.wrapping_add(1);
        let revision = self.cache_revision;
        cx.spawn(async move |this, cx| {
            let worker = session.clone();
            let staged = cx
                .background_executor()
                .spawn(async move { snapshot.stage(&path, &worker).map(|file| (file, path)) })
                .await;
            if let Some((file, path)) = staged {
                this.update(cx, |this, _| {
                    // Never recreate the cache after logout or replace a newer snapshot.
                    if this.same_session(&session) && this.cache_revision == revision {
                        let _ = file.persist(path);
                    }
                })
                .ok();
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_cache_is_bound_to_the_session_and_rejects_damage() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let session = Session::new(crate::api::Credentials::decode("test-session-a"));
        let mut library = Library {
            user_id: Some(7),
            ..Default::default()
        };
        library.account = Some(
            serde_json::from_value(serde_json::json!({
                "id":7,"name":"Example","description":"","city":"","permalink":"example",
                "first_name":"","last_name":"","country":""
            }))
            .unwrap(),
        );
        library.liked.insert(99);
        let mut view = LibraryView::default();
        view.collection.created.insert("playlist".into());
        let snapshot = Snapshot { library, view };
        snapshot
            .stage(&path, &session)
            .unwrap()
            .persist(&path)
            .unwrap();
        let cached = Snapshot::read_from(&path, &session).unwrap();
        assert!(cached.library.liked.contains(&99));
        assert!(cached.view.collection.created.contains("playlist"));
        assert!(Snapshot::read_from(&path, &Session::new(None)).is_none());
        assert!(
            Snapshot::read_from(
                &path,
                &Session::new(crate::api::Credentials::decode("test-session-b"))
            )
            .is_none()
        );
        let mut bytes = storage::read(&path, MAX_BYTES).unwrap().unwrap();
        assert!(!bytes.windows(14).any(|w| w == b"test-session-a"));
        bytes[0] ^= 1;
        storage::stage(&path, &bytes)
            .unwrap()
            .persist(&path)
            .unwrap();
        assert!(Snapshot::read_from(&path, &session).is_none());
        storage::remove(&path).unwrap();
        assert!(Snapshot::read_from(&path, &session).is_none());
    }
}
