//! Remembers request ids for a fixed window so a signed request can be used only once
//! (src/lib/server/replay-guard.ts).

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

pub struct ReplayGuard {
    window: Duration,
    max_entries: usize,
    expires: HashMap<String, Instant>,
    order: VecDeque<(String, Instant)>,
}

impl ReplayGuard {
    pub fn new(window: Duration, max_entries: usize) -> ReplayGuard {
        ReplayGuard { window, max_entries, expires: HashMap::new(), order: VecDeque::new() }
    }

    fn prune(&mut self, at: Instant) {
        // Every entry has the same lifetime: the oldest come first.
        while let Some((key, expires_at)) = self.order.front().cloned() {
            if expires_at > at {
                break;
            }
            self.order.pop_front();
            if self.expires.get(&key) == Some(&expires_at) {
                self.expires.remove(&key);
            }
        }
    }

    /// True the first time an id is seen within the window, false for a replay.
    pub fn claim_at(&mut self, id: &str, at: Instant) -> bool {
        self.prune(at);
        if let Some(expires_at) = self.expires.get(id)
            && *expires_at > at
        {
            return false;
        }
        // Only signed requests reach this point: the cap is a safety net against memory growth.
        while self.expires.len() >= self.max_entries {
            let Some((oldest, expires_at)) = self.order.pop_front() else { break };
            if self.expires.get(&oldest) == Some(&expires_at) {
                self.expires.remove(&oldest);
            }
        }
        let expires_at = at + self.window;
        self.expires.insert(id.to_string(), expires_at);
        self.order.push_back((id.to_string(), expires_at));
        true
    }

    pub fn claim(&mut self, id: &str) -> bool {
        self.claim_at(id, Instant::now())
    }

    pub fn len(&self) -> usize {
        self.expires.len()
    }

    pub fn is_empty(&self) -> bool {
        self.expires.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_replays_within_the_window() {
        let start = Instant::now();
        let mut guard = ReplayGuard::new(Duration::from_millis(1000), 100);
        assert!(guard.claim_at("a", start));
        assert!(!guard.claim_at("a", start + Duration::from_millis(999)));
        assert!(guard.claim_at("a", start + Duration::from_millis(1000)));
        assert!(guard.claim_at("b", start));
    }

    #[test]
    fn caps_memory() {
        let start = Instant::now();
        let mut guard = ReplayGuard::new(Duration::from_secs(60), 2);
        assert!(guard.claim_at("a", start));
        assert!(guard.claim_at("b", start));
        assert!(guard.claim_at("c", start));
        assert_eq!(guard.len(), 2);
        // "a" was evicted to stay under the cap.
        assert!(guard.claim_at("a", start));
    }
}
