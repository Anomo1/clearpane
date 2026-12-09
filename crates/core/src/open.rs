//! Small helpers for work on all cores.
use std::sync::atomic::Ordering;

/// Runs `f` for 0..n on several threads.
pub fn each(threads: usize, n: usize, f: &(dyn Fn(usize) + Sync)) {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let next = &next;
    if n < 2 { if n == 1 { f(0); } return; }
    std::thread::scope(|s| for _ in 0..threads.min(n) {
        s.spawn(move || loop { let i = next.fetch_add(1, Ordering::Relaxed); if i >= n { return; } f(i); });
    });
}

/// Runs `f(row number, row)` for every row on all cores.
pub fn each_row(px: &mut [u8], stride: usize, f: &(dyn Fn(usize, &mut [u8]) + Sync)) {
    let h = px.len() / stride.max(1);
    let n = std::thread::available_parallelism().map_or(4, |n| n.get()).min(h.div_ceil(16)).max(1);
    let per = h.div_ceil(n).max(1);
    std::thread::scope(|s| for (i, part) in px.chunks_mut(per * stride).enumerate() {
        s.spawn(move || for (r, row) in part.chunks_mut(stride).enumerate() { f(i * per + r, row); });
    });
}
