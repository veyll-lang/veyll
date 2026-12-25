//! Deterministic work-stealing parallel execution utilities for `veyl-solver`.
//!
//! All parallel combinators preserve canonical input index ordering (`0..items.len()`)
//! so branch IDs, pruning order, and BLAKE3 state hashes are bit-for-bit identical
//! regardless of thread count (`1..N`).

use std::sync::atomic::{AtomicUsize, Ordering};

/// Resolve `threads == 0` to host logical core count, clamping to at least `1`.
pub fn resolve_thread_count(threads: usize) -> usize {
    if threads == 0 {
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .max(1)
    } else {
        threads.max(1)
    }
}

/// Execute `f(index, &item)` across `worker_count` scoped threads using an
/// `AtomicUsize` work-stealing cursor, returning results in canonical `0..items.len()` order.
pub fn parallel_map_indexed<T, R, F>(items: &[T], worker_count: usize, f: F) -> Vec<R>
where
    T: Sync,
    R: Send,
    F: Fn(usize, &T) -> R + Sync,
{
    let n = items.len();
    if n == 0 {
        return Vec::new();
    }
    let threads = worker_count.max(1).min(n);
    if threads == 1 {
        return items
            .iter()
            .enumerate()
            .map(|(i, item)| f(i, item))
            .collect();
    }

    let cursor = AtomicUsize::new(0);
    let mut batches: Vec<Vec<(usize, R)>> = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(threads);
        for _ in 0..threads {
            handles.push(scope.spawn(|| {
                let mut local = Vec::new();
                loop {
                    let idx = cursor.fetch_add(1, Ordering::Relaxed);
                    if idx >= n {
                        break;
                    }
                    let res = f(idx, &items[idx]);
                    local.push((idx, res));
                }
                local
            }));
        }
        handles
            .into_iter()
            .map(|h| h.join().expect("parallel solver worker panicked"))
            .collect()
    });

    let mut ordered: Vec<(usize, R)> = Vec::with_capacity(n);
    for mut b in batches.drain(..) {
        ordered.append(&mut b);
    }
    ordered.sort_by_key(|(idx, _)| *idx);
    ordered.into_iter().map(|(_, r)| r).collect()
}
