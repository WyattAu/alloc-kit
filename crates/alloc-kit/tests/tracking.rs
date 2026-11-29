//! End-to-end: install the tracking allocator, allocate, watch counters.
//! This integration test binary installs Tracking as its global
//! allocator; every allocation below is counted (including proptest's,
//! which is why these are plain assertions, not property tests).
//!
//! ONE test, deliberately: global counters are process-wide, and the
//! libtest harness itself allocates when it spawns the next sibling
//! test's thread (observed on CI as allocations landing inside another
//! test's measurement window under --test-threads=4). A single test is
//! the only shape where the window is genuinely exclusive.

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use alloc_kit::{reset, snapshot, Budget};

#[global_allocator]
static TRACKING: alloc_kit::Tracking = alloc_kit::Tracking;

#[test]
fn counters_budgets_and_recovery() {
    // --- counting -------------------------------------------------------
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

    // --- guard: inside caps passes ---------------------------------------
    reset();
    let v = vec![1_u8; 32];
    let snap = snapshot();
    let b = Budget {
        max_allocs: usize::MAX,
        max_live_bytes: usize::MAX,
    };
    b.check("generous", snap).expect("uncapped passes");
    drop(v);

    // --- recovery: live bytes return to baseline -------------------------
    reset();
    let before = snapshot().live_bytes;
    let v = vec![7_u8; 4096];
    assert!(snapshot().live_bytes >= before + 4096);
    drop(v);
    assert_eq!(snapshot().live_bytes, before, "leak would show here");
}
