//! End-to-end: install the tracking allocator, allocate, watch counters.
//! This integration test binary installs Tracking as its global
//! allocator; every allocation below is counted (including proptest's,
//! which is why these are plain #[test]s, not property tests).

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::{Mutex, MutexGuard};

use alloc_kit::{reset, snapshot, Budget};

#[global_allocator]
static TRACKING: alloc_kit::Tracking = alloc_kit::Tracking;

/// Global counters are process-wide, so the libtest harness's default
/// parallelism (CI passes --test-threads=4) would interleave allocations
/// across tests and corrupt every measurement. Every test holds this for
/// its whole body: the tests are microseconds, serialization is free.
static MEASURE: Mutex<()> = Mutex::new(());

fn exclusive() -> MutexGuard<'static, ()> {
    MEASURE.lock().expect("measurement mutex poisoned")
}

/// A deterministic allocation burst with no other allocator noise
/// possible in-process (the mutex above makes that claim true under
/// parallel libtest): whatever we count, we allocated.
#[test]
fn counters_track_allocations_and_deallocations() {
    let _guard = exclusive();
    reset();
    let before = snapshot();

    let mut v: Vec<u64> = Vec::with_capacity(64);
    v.push(1);
    drop(v);

    let after = snapshot();
    assert!(
        after.total_allocs > before.total_allocs,
        "allocations must count"
    );
    assert_eq!(
        after.live_allocs, before.live_allocs,
        "dropped all: live back to baseline"
    );
}

#[test]
fn budget_guard_passes_inside_caps() {
    let _guard = exclusive();
    reset();
    let v = vec![1_u8; 32];
    let snap = snapshot();
    let b = Budget {
        max_allocs: usize::MAX,
        max_live_bytes: usize::MAX,
    };
    b.check("generous", snap).expect("uncapped passes");
    drop(v);
}

#[test]
fn live_bytes_recover_after_drop() {
    let _guard = exclusive();
    reset();
    let before = snapshot().live_bytes;
    let v = vec![7_u8; 4096];
    assert!(snapshot().live_bytes >= before + 4096);
    drop(v);
    assert_eq!(snapshot().live_bytes, before, "leak would show here");
}
