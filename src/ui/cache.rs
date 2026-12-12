use crate::api::{Item, PlaylistDetail};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

// FIFO keeps the draw path read-only. We charge payload capacities, not allocator overhead.
pub(super) struct Cache<T> {
    entries: HashMap<String, Arc<T>>,
    order: VecDeque<(String, usize)>,
    used: usize,
    limit: usize,
}
impl<T> Cache<T> {
    pub fn new(limit: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            used: 0,
            limit,
        }
    }
    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.used = 0;
    }
    pub fn get(&self, key: &str) -> Option<&Arc<T>> {
        self.entries.get(key)
    }
    pub fn insert(&mut self, key: String, value: T, bytes: usize) {
        if let Some(index) = self.order.iter().position(|(k, _)| *k == key) {
            self.used -= self.order.remove(index).unwrap().1;
            self.entries.remove(&key);
        }
        let cost = bytes + 2 * key.capacity() + size_of::<T>();
        if cost > self.limit {
            return;
        }
        while self.used + cost > self.limit {
            let Some((old, n)) = self.order.pop_front() else {
                break;
            };
            self.entries.remove(&old);
            self.used -= n;
        }
        self.used += cost;
        self.order.push_back((key.clone(), cost));
        self.entries.insert(key, Arc::new(value));
    }
}
fn item_bytes(item: &Item) -> usize {
    item.id.capacity()
        + item.title.capacity()
        + item.subtitle.capacity()
        + item.genre.capacity()
        + item.created.capacity()
        + [&item.artwork, &item.waveform, &item.permalink]
            .into_iter()
            .flatten()
            .map(String::capacity)
            .sum::<usize>()
}
impl Cache<PlaylistDetail> {
    pub fn store(&mut self, key: String, detail: PlaylistDetail) {
        let size = item_bytes(&detail.item)
            + detail.description.capacity()
            + detail.tracks.capacity() * size_of::<Item>()
            + detail.tracks.iter().map(item_bytes).sum::<usize>();
        self.insert(key, detail, size)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_replacement_and_eviction() {
        let mut c = Cache::new(100);
        c.insert("a".into(), 1, 60);
        c.insert("a".into(), 2, 20);
        c.insert("b".into(), 3, 50);
        assert_eq!(**c.get("a").unwrap(), 2);
        c.insert("c".into(), 4, 80);
        assert!(c.get("a").is_none() && c.get("b").is_none());
        assert!(c.used <= 100);
    }
}
