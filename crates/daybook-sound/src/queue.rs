use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard};

/// What waits to be played.
#[derive(Default)]
pub struct Queue {
    inner: Mutex<Inner>,
    more: Condvar,
}

#[derive(Default)]
struct Inner {
    sound: VecDeque<i16>,
    closed: bool,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn add(&self, sound: Vec<i16>) {
        self.lock().sound.extend(sound);
        self.more.notify_all();
    }

    pub fn clear(&self) {
        self.lock().sound.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.lock().sound.is_empty()
    }

    #[cfg_attr(target_os = "macos", allow(dead_code, reason = "only a thread of its own waits"))]
    pub fn close(&self) {
        self.lock().closed = true;
        self.more.notify_all();
    }

    #[cfg_attr(target_os = "macos", allow(dead_code, reason = "only a thread of its own waits"))]
    pub fn is_open(&self) -> bool {
        !self.lock().closed
    }

    /// Up to `most` samples, without waiting.
    pub fn take(&self, most: usize) -> Vec<i16> {
        let mut inner = self.lock();
        let n = most.min(inner.sound.len());
        inner.sound.drain(..n).collect()
    }

    /// Wait for sound. False when it is closed.
    #[cfg_attr(target_os = "macos", allow(dead_code, reason = "only a thread of its own waits"))]
    pub fn wait(&self) -> bool {
        let mut inner = self.lock();
        while inner.sound.is_empty() && !inner.closed {
            inner = self.more.wait(inner).unwrap_or_else(|e| e.into_inner());
        }
        !inner.closed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_comes_out_in_order_and_hushing_drops_the_rest() {
        let q = Queue::default();
        q.add(vec![1, 2, 3]);
        q.add(vec![4]);
        assert_eq!((q.take(3), q.is_empty()), (vec![1, 2, 3], false));
        q.clear();
        assert!(q.is_empty() && q.take(3).is_empty());
        q.close();
        assert!(!q.wait());
    }
}
