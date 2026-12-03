//! Allocation budgeting for the estate (roadmap M-5/M-6).
//!
//! A counting wrapper over the system allocator plus [`Budget`] guards.
//! The pattern: a crate's integration test installs the tracking
//! allocator, runs the hot-path code, then asserts a budget read from a
//! `*.budget` file committed next to the test. A regression that starts
//! allocating (or leaks) fails CI with the measured numbers, not a vibe.
//!
//! Budget file format (one budget per line, `#` comments):
//!
//! ```text
//! hot-path-iter max_allocs=0 max_live_bytes=0
//! ring-new      max_allocs=1 max_live_bytes=8192
//! ```
//!
//! This is infrastructure, not a hot-path crate: std, allocation on the
//! measurement path, and no `no_std` aspirations (ADR-0022 reserved the
//! gate position; the rust-kit `budgets` input runs the syntax check).

#![deny(unsafe_code)]
// The Tracking GlobalAlloc impl is this crate's entire purpose: the
// unsafe surface is two delegating calls to System with SAFETY comments.
#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt;
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

static TOTAL_ALLOCS: AtomicUsize = AtomicUsize::new(0);
static LIVE_ALLOCS: AtomicUsize = AtomicUsize::new(0);
static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);

/// Counting allocator wrapping [`System`]. Install once per test binary:
///
/// ```ignore
/// #[global_allocator]
/// static TRACKING: alloc_kit::Tracking = alloc_kit::Tracking;
/// ```
///
/// Counters are process-global: call [`reset`] at test start, then
/// [`assert_budget`] after the measured section. Reentrant allocation
/// inside the assertion machinery itself is counted too: reset, measure,
/// snapshot, then assert on the snapshot (see [`Snapshot`]).
pub struct Tracking;

unsafe impl GlobalAlloc for Tracking {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = System.alloc(layout);
        // SAFETY: ptr came from System.alloc; null means failure, only
        // successes are counted. Layout matches the dealloc call site.
        if !ptr.is_null() {
            TOTAL_ALLOCS.fetch_add(1, Ordering::Relaxed);
            LIVE_ALLOCS.fetch_add(1, Ordering::Relaxed);
            LIVE_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: caller upholds the GlobalAlloc contract (ptr from
        // alloc with this layout); counter decrement mirrors alloc.
        System.dealloc(ptr, layout);
        LIVE_ALLOCS.fetch_sub(1, Ordering::Relaxed);
        LIVE_BYTES.fetch_sub(layout.size(), Ordering::Relaxed);
    }
}

/// Point-in-time reading of the counters; asserting against a snapshot
/// avoids counting the assertion's own allocations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Snapshot {
    /// Allocations since the last [`reset`].
    pub total_allocs: usize,
    /// Outstanding allocations at snapshot time.
    pub live_allocs: usize,
    /// Outstanding bytes at snapshot time.
    pub live_bytes: usize,
}

/// Zero the counters (call at test start; snapshots make ordering safe).
pub fn reset() {
    TOTAL_ALLOCS.store(0, Ordering::Relaxed);
    LIVE_ALLOCS.store(0, Ordering::Relaxed);
    LIVE_BYTES.store(0, Ordering::Relaxed);
}

/// Kani model-checking harnesses (A3 tier): exhaustive coverage of
/// the accounting, budget, and parser contracts; results in
/// REQUIREMENTS.md.
#[cfg(kani)]
mod verify;

/// Read the counters without stopping the world.
#[must_use]
pub fn snapshot() -> Snapshot {
    Snapshot {
        total_allocs: TOTAL_ALLOCS.load(Ordering::Relaxed),
        live_allocs: LIVE_ALLOCS.load(Ordering::Relaxed),
        live_bytes: LIVE_BYTES.load(Ordering::Relaxed),
    }
}

/// Caps for one budget name, parsed from a `*.budget` line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    /// Maximum allocations in the measured window; `usize::MAX` = uncapped.
    pub max_allocs: usize,
    /// Maximum live bytes at window end; `usize::MAX` = uncapped.
    pub max_live_bytes: usize,
}

/// Which budget, and by how much, a snapshot exceeded its caps.
#[derive(Debug)]
pub struct BudgetViolation {
    /// The budget name from the `*.budget` file.
    pub name: String,
    /// Measured counters.
    pub actual: Snapshot,
    /// The caps that were violated.
    pub budget: Budget,
}

impl fmt::Display for BudgetViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "budget '{}' violated: allocs {} (max {}), live bytes {} (max {})",
            self.name,
            self.actual.total_allocs,
            self.budget.max_allocs,
            self.actual.live_bytes,
            self.budget.max_live_bytes
        )
    }
}

impl Budget {
    /// `Ok(())` when the snapshot is inside both caps.
    ///
    /// # Errors
    ///
    /// Returns [`BudgetViolation`] naming the budget when either cap is
    /// exceeded by the snapshot.
    pub fn check(&self, name: &str, actual: Snapshot) -> Result<(), BudgetViolation> {
        if actual.total_allocs > self.max_allocs || actual.live_bytes > self.max_live_bytes {
            Err(BudgetViolation {
                name: name.to_string(),
                actual,
                budget: *self,
            })
        } else {
            Ok(())
        }
    }
}

/// Parse a `*.budget` file into `(name, Budget)` pairs.
///
/// # Errors
///
/// Errors name the file and line: a budget file is a contract, and a
/// malformed line must fail loudly, not silently skip.
pub fn parse_budget_file(contents: &str) -> Result<Vec<(String, Budget)>, String> {
    let mut out = Vec::new();
    for (idx, line) in contents.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        // `line` is trimmed above, so the first token always has content.
        let name = parts.next().unwrap_or_default().to_string();
        let mut b = Budget {
            max_allocs: usize::MAX,
            max_live_bytes: usize::MAX,
        };
        let mut saw_key = false;
        for kv in parts {
            let (k, v) = kv
                .split_once('=')
                .ok_or_else(|| format!("line {}: '{}' is not key=value", idx + 1, kv))?;
            let val: usize = v
                .parse()
                .map_err(|_| format!("line {}: '{}' is not a number", idx + 1, v))?;
            match k {
                "max_allocs" => b.max_allocs = val,
                "max_live_bytes" => b.max_live_bytes = val,
                other => return Err(format!("line {}: unknown key '{other}'", idx + 1)),
            }
            saw_key = true;
        }
        if !saw_key {
            // a capless budget is a typo, not a placeholder; explicit
            // usize::MAX values are the documented uncapped form
            return Err(format!("line {}: '{}' sets no caps", idx + 1, name));
        }
        out.push((name, b));
    }
    Ok(out)
}

/// Load budgets from a `*.budget` path.
///
/// # Errors
///
/// Fails on unreadable files and on any parse error from
/// [`parse_budget_file`], with the path in the message.
pub fn load_budget_file(path: &std::path::Path) -> Result<Vec<(String, Budget)>, String> {
    let contents = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse_budget_file(&contents)
}
