# REQUIREMENTS.md — alloc-kit

Proof tiers for the allocation-budgeting infrastructure: the
`Tracking` global allocator's counters and the `Budget` guard. The
accounting contract — every successful allocation is counted exactly
once, frees return the accounting exactly, budgets refuse what they
must and never over-account — is claimed at two tiers; this file
lists the evidence per tier (A3 acceptance). The crate is
single-threaded by contract (process-wide counters, documented
one-test-per-binary in `tests/tracking.rs`), so kani covers the whole
pure surface; there is no concurrency claim to defer to loom.

## Unit + property tier (`tests/tracking.rs` + `tests/budgets.rs`)

Counting/budget/recovery end-to-end through the real global allocator
(one test per binary — process-wide counters make per-test windows
exclusive, the shape proven necessary on CI), and the parser contract
of `*.budget` files: parse + comment skipping, exact caps per key,
loud malformed lines naming the line, `usize::MAX` as the uncapped
default, file loading.

## Model-checking tier (kani, `src/verify.rs`)

Exhaustive over symbolic bounded inputs — the unit tests only sample.
Scope: single-threaded, direct `GlobalAlloc` calls on owned pointers,
≤ 4 outstanding allocations, sizes 1..=64, ≤ 8 allocator ops per
proof; unwind 24 (P2 is loop-free arithmetic, but its Err arm's
`String == &str` compare lowers to kani's memcmp model with a
SYMBOLIC length, which unrolls unboundedly without a bound; P1's
sequence loops trip ≤ 4). The `*.budget` parser is NOT claimed at
this tier — see the scope note below. Verified with cargo-kani 0.67.0
on 2026-12-03; rerun via `cargo kani -Z unstable-options
--ignore-global-asm` from the crate directory.

| ID | Property | Harness | Result |
|---|---|---|---|
| P1 | Accounting exactness: over a bounded alloc/free sequence the snapshot equals the sum of successful allocations (counts and bytes); freeing everything returns `live_*` to exactly zero while `total_allocs` keeps the successes | `allocation_accounting_is_exact_over_bounded_sequences` | VERIFIED (4 slots, sizes 1..=64; 245 checks) |
| P2 | Budget enforcement: `Budget::check` accepts iff BOTH caps hold; a violation carries the exact measured numbers, caps, and name (no over-accounting); `usize::MAX` caps are the documented uncapped form | `budget_enforcement_is_exact_full_domain` | VERIFIED (full `usize` domain; 294 checks) |
| P3 | Parser contract (`*.budget` files): NOT CLAIMED at the kani tier — carried by the unit tier (see above) | — | NOT CLAIMED (CBMC convergence wall, see scope note) |

539 checks total, 0 failed.

**Scope note (why P3 is not claimed):** six formulations of the
parser harnesses were built and run — symbolic totality at 8 and 4
bytes over a reduced alphabet, concrete-template exactness, a
symbolic-cap round trip (cap ≤ 999 to dodge the multiplier circuits),
and four one-defect-class loudness harnesses — and every one symexed
past the 900 s window without completing. The parser's surface is
std string machinery (`lines`/`trim`/`split_whitespace`/`parse`/
`format!`) whose symbolic-LENGTH buffers force every scan loop to
unroll to the unwind bound; symbolic digits also stall
`parse::<usize>` through `char::to_digit`'s unicode machinery, and
symbolic-cap round trips encode 64-bit multiplier circuits (the same
multiplier-width wall math-cat's REQUIREMENTS.md records). This is a
CBMC convergence limitation, not a crate defect; the parser is
unit-covered as listed above. The retired harness formulations are
preserved in the verify.rs header for whoever revisits with a string-
capable engine.

## Lean tier

Not claimed. The verified properties are integer accounting that
kani exhausts on the bounded domain; a Lean statement would restate
saturating counter arithmetic. Claim it only if a cross-crate theorem
(e.g. budget composition across a pipeline's stages) needs it.

## Measurement tier

| Crate | Tier | Why | MS items N/A |
|---|---|---|---|
| alloc-kit | T2 | Measurement infrastructure (allocation budgets) consumed by every crate's tests | MS-2 (no bench target exists; the guard is exercised by tests/tracking.rs), MS-6 (no service or deployment to attach percentile budgets to), MS-7 (not distributed as a binary), MS-12 (no telemetry or sampling estimators) |

All items not listed N/A apply at the T2 column of the measurement
standard (MS-1 is this declaration; gating where the column marks G,
advisory where it marks A).
