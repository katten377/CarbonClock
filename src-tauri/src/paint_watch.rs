// Per-window first/last paint timestamps. One healthy display cannot hide a
// failed second display. The child fails open on startup or repaint failure.
use std::{collections::BTreeMap, sync::{Mutex, atomic::{AtomicUsize, Ordering::SeqCst}}};
pub struct PaintWatch {
    expected: AtomicUsize,
    frames: Mutex<BTreeMap<usize, (i64, i64)>>,
}
impl PaintWatch {
    pub const fn new() -> Self {
        Self { expected: AtomicUsize::new(0), frames: Mutex::new(BTreeMap::new()) }
    }
    pub fn expected(&self, n: usize) { self.expected.store(n, SeqCst); }
    pub fn painted(&self, window: usize, now: i64) {
        if let Ok(mut frames)=self.frames.lock() {
            frames.entry(window).and_modify(|f| f.1=now).or_insert((now,now));
        }
    }
    fn bounds(&self) -> Option<(i64,i64)> {
        let n=self.expected.load(SeqCst);
        let frames=self.frames.lock().ok()?;
        if n==0 || frames.len()!=n { return None; }
        Some((frames.values().map(|f| f.0).max()?, frames.values().map(|f| f.1).min()?))
    }
    pub fn healthy(&self, now: i64, began: i64) -> bool {
        self.bounds().map_or(now-began<=5000, |(_, oldest)| now-oldest<=1800)
    }
    pub fn complete(&self, now:i64, deadline:i64, duration:i64) -> bool {
        self.bounds().is_some_and(|(first,oldest)|
            now-oldest<=1800 && deadline-first>=duration.saturating_sub(500))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_displays_have_to_paint_and_remain_current() {
        let w=PaintWatch::new();w.expected(2);w.painted(1,100);
        assert!(w.healthy(100,0));assert!(!w.complete(5000,5000,5000));
        w.painted(2,200);w.painted(1,4900);w.painted(2,4900);
        assert!(w.complete(5000,5000,5000));
        w.painted(1,8000);assert!(!w.healthy(8000,0));
    }
    #[test]
    fn late_first_paint_cannot_count_as_full_break() {
        let w=PaintWatch::new();w.expected(1);w.painted(1,4800);
        assert!(w.healthy(4800,0));assert!(!w.complete(5000,5000,5000));
    }
}
