//! Kani verification harnesses (A3 proof tier, model checking).
//!
//! The crate's accounting contract — every successful allocation is
//! counted, freeing returns the accounting exactly, budgets refuse
//! what they must and never over-account — is checked EXHAUSTIVELY
//! over symbolic bounded inputs, which property tests only sample.
//! Run with `cargo kani` from the crate directory; results are
//! recorded in REQUIREMENTS.md.
//!
//! Properties:
//! - P1 accounting exactness: over a bounded alloc/free sequence
//!   (4 slots, symbolic sizes 1..=64) the snapshot equals the sum of
//!   successful allocations (counts and bytes), and freeing
//!   everything returns `live_*` to exactly zero while `total_allocs`
//!   keeps the successes.
//! - P2 budget enforcement: `Budget::check` accepts a snapshot iff
//!   BOTH caps hold, refuses otherwise, and the violation carries the
//!   exact measured numbers and caps (no over-accounting); `usize::MAX`
//!   caps behave as documented uncapped.
//! - P3 parser contract: NOT CLAIMED at the kani tier. Six
//!   formulations of the parser harnesses (symbolic totality at 8
//!   and 4 bytes, concrete-template exactness, symbolic-cap round
//!   trip, and the four one-defect-class loudness harnesses) all
//!   symexed past every usable window: the parser's surface is
//!   std string machinery (`lines`/`trim`/`split_whitespace`/`parse`/
//!   `format!`) whose symbolic-LENGTH buffers make every scan loop
//!   unroll to the unwind bound — a CBMC convergence wall, not a
//!   crate defect. The parser contract stays with the unit tier
//!   (`tests/budgets.rs`: parse+skip, exact caps, loud malformed
//!   lines, uncapped defaults) and the property tier.
//! - (retired bounds note) symbolic digits stall `parse::<usize>`
//!   via `char::to_digit`'s unicode machinery; symbolic-cap round
//!   trips encode 64-bit multiplier circuits (the math-cat
//!   multiplier-width wall).
//!
//! Bounds (recorded in REQUIREMENTS.md): ≤ 4 outstanding allocations,
//! sizes in 1..=64, ≤ 8 allocator ops per proof; parser inputs are
//! concrete templates (symbolic digits stall `parse::<usize>` via
//! `char::to_digit`'s unicode machinery, and symbolic-length fmt
//! strings make every scan loop unroll to the unwind bound); unwind
//! 24 everywhere (kani's memcmp model on `String == &str` compares
//! has a symbolic length and unrolls unboundedly without it).
#![allow(dead_code)]

use crate::{Budget, Snapshot, Tracking, reset, snapshot};
use core::ptr::null_mut;
use std::alloc::{GlobalAlloc, Layout};

/// P1: allocation accounting over a bounded alloc/free sequence —
/// the counters are exactly the sum of what actually happened.
/// (Symbolic-text parser totality was attempted and retired — see
/// the header.)
#[kani::proof]
#[kani::unwind(16)]
fn allocation_accounting_is_exact_over_bounded_sequences() {
    reset();
    let mut ptrs: [*mut u8; 4] = [null_mut(); 4];
    let mut sizes = [0usize; 4];
    let mut succeeded = 0usize;
    let mut live_bytes = 0usize;
    // alloc phase: ≤ 4 ops with symbolic bounded sizes
    for slot in 0..4 {
        let size: usize = kani::any();
        kani::assume((1..=64).contains(&size));
        if let Ok(layout) = Layout::from_size_align(size, 8) {
            // SAFETY: layout is a valid constructed Layout; the
            // returned pointer is freed with the same layout below.
            let ptr = unsafe { Tracking.alloc(layout) };
            ptrs[slot] = ptr;
            sizes[slot] = size;
            if !ptr.is_null() {
                succeeded += 1;
                live_bytes += size;
            }
        }
    }
    let mid = snapshot();
    assert_eq!(
        mid.total_allocs, succeeded,
        "every successful allocation must be counted exactly once"
    );
    assert_eq!(
        mid.live_allocs, succeeded,
        "live allocation count must equal the successes"
    );
    assert_eq!(
        mid.live_bytes, live_bytes,
        "live bytes must equal the sum of live allocation sizes"
    );
    // free phase: every live pointer returns to the accounting exactly
    for slot in (0..4).rev() {
        let ptr = ptrs[slot];
        if !ptr.is_null() {
            // SAFETY: ptr came from Tracking.alloc with this exact
            // layout, is still live, and is freed exactly once (the
            // reverse pass visits each slot a single time).
            if let Ok(layout) = Layout::from_size_align(sizes[slot], 8) {
                unsafe { Tracking.dealloc(ptr, layout) };
            }
        }
    }
    let end = snapshot();
    assert_eq!(end.live_allocs, 0, "frees must drain the live count");
    assert_eq!(end.live_bytes, 0, "frees must return every live byte");
    assert_eq!(
        end.total_allocs, succeeded,
        "total allocation count is unaffected by frees"
    );
}

/// P2: budget enforcement on the FULL domain — `check` accepts iff
/// both caps hold, and a violation carries the exact snapshot and
/// caps; `usize::MAX` caps are uncapped as documented. Unwind 24:
/// loop-free arithmetic, but the Err arm's `String == &str` compare
/// lowers to kani's memcmp model with a SYMBOLIC length — without a
/// bound it unrolls unboundedly (5700+ iterations observed).
#[kani::proof]
#[kani::unwind(24)]
fn budget_enforcement_is_exact_full_domain() {
    let actual = Snapshot {
        total_allocs: kani::any(),
        live_allocs: kani::any(),
        live_bytes: kani::any(),
    };
    let budget = Budget {
        max_allocs: kani::any(),
        max_live_bytes: kani::any(),
    };
    let allowed =
        actual.total_allocs <= budget.max_allocs && actual.live_bytes <= budget.max_live_bytes;
    match budget.check("probe", actual) {
        Ok(()) => assert!(allowed, "a snapshot inside both caps must pass"),
        Err(violation) => {
            assert!(!allowed, "a snapshot exceeding a cap must be refused");
            assert_eq!(
                violation.actual.total_allocs, actual.total_allocs,
                "violations must report the measured counts, never over-account"
            );
            assert_eq!(violation.actual.live_bytes, actual.live_bytes);
            assert_eq!(violation.budget, budget, "violations must report the caps");
            assert_eq!(violation.name, "probe", "violations must name the budget");
        }
    }
    let uncapped = Budget {
        max_allocs: usize::MAX,
        max_live_bytes: usize::MAX,
    };
    assert!(
        uncapped.check("probe", actual).is_ok(),
        "usize::MAX caps are the documented uncapped form"
    );
}

