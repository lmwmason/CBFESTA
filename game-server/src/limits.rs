//! Protections that keep a login/QR rush from taking the whole server down.
use std::{collections::HashMap, sync::Mutex, time::{Duration, Instant}};

/// Fixed-window counter per key (client IP). In-memory on purpose: one instance, no extra infrastructure.
/// shortcut: per-process state, move to Redis/Postgres if the API ever runs on more than one instance.
pub struct RateLimiter { max: u32, window: Duration, hits: Mutex<HashMap<String, (Instant, u32)>> }

impl RateLimiter {
    pub fn new(max: u32, window: Duration) -> Self { Self { max, window, hits: Mutex::new(HashMap::new()) } }

    pub fn allow(&self, key: &str) -> bool { self.allow_at(key, Instant::now()) }

    fn allow_at(&self, key: &str, now: Instant) -> bool {
        let mut hits = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        if hits.len() > 10_000 { hits.retain(|_, (start, _)| now.duration_since(*start) < self.window); }
        let entry = hits.entry(key.to_string()).or_insert((now, 0));
        if now.duration_since(entry.0) >= self.window { *entry = (now, 0); }
        entry.1 += 1;
        entry.1 <= self.max
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocks_after_max_and_recovers_next_window() {
        let l = RateLimiter::new(2, Duration::from_secs(60));
        let t = Instant::now();
        assert!(l.allow_at("a", t) && l.allow_at("a", t) && !l.allow_at("a", t));
        assert!(l.allow_at("b", t)); // other clients unaffected
        assert!(l.allow_at("a", t + Duration::from_secs(61)));
    }
}
