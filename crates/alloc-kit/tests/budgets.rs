//! Budget mechanics end-to-end: the tracking allocator counts, budget
//! files parse, violations name the culprit. Note: this test binary uses
//! the default System allocator (the `#[global_allocator]` install happens
//! in the CONSUMER'S test binary, so we test counters via a dedicated
//! cfg-test allocator in tests/tracking.rs).

#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![allow(clippy::indexing_slicing)]

use alloc_kit::{parse_budget_file, Budget, Snapshot};

const SAMPLE: &str = "
# estate budget file: `name max_allocs=<n> max_live_bytes=<n>` per line
hot-path-iter max_allocs=0 max_live_bytes=0
ring-new      max_allocs=1 max_live_bytes=8192
uncapped      max_allocs=18446744073709551615 max_live_bytes=18446744073709551615
";

#[test]
fn budget_file_parses_and_skips_comments() {
    let budgets = parse_budget_file(SAMPLE).expect("sample must parse");
    assert_eq!(budgets.len(), 3, "comment and blank lines skipped");
    let (name, hot) = &budgets[0];
    assert_eq!(name, "hot-path-iter");
    assert_eq!(
        *hot,
        Budget {
            max_allocs: 0,
            max_live_bytes: 0
        }
    );
}

#[test]
fn violation_names_budget_and_carries_numbers() {
    let b = Budget {
        max_allocs: 2,
        max_live_bytes: 100,
    };
    let snap = Snapshot {
        total_allocs: 3,
        live_allocs: 2,
        live_bytes: 64,
    };
    let err = b
        .check("hot-path-iter", snap)
        .expect_err("3 allocs > cap 2");
    assert_eq!(err.name, "hot-path-iter");
    assert_eq!(err.actual.total_allocs, 3);
    let msg = err.to_string();
    assert!(msg.contains('3') && msg.contains("hot-path-iter"), "{msg}");
}

#[test]
fn inside_budget_is_ok() {
    let b = Budget {
        max_allocs: 5,
        max_live_bytes: 100,
    };
    let snap = Snapshot {
        total_allocs: 5,
        live_allocs: 1,
        live_bytes: 99,
    };
    assert!(b.check("ok", snap).is_ok());
}

#[test]
fn malformed_lines_fail_loudly() {
    assert!(
        parse_budget_file("just-a-name").is_err(),
        "missing key=value"
    );
    assert!(
        parse_budget_file("x max_allocs=nope").is_err(),
        "non-numeric"
    );
    assert!(parse_budget_file("x bogus=1").is_err(), "unknown key");
    assert!(parse_budget_file("=1").is_err(), "empty name");
}

#[test]
fn uncapped_is_usize_max() {
    let budgets = parse_budget_file(
        "uncapped max_allocs=18446744073709551615 max_live_bytes=18446744073709551615",
    )
    .expect("usize::MAX values parse");
    let (_, b) = &budgets[0];
    assert_eq!(b.max_allocs, usize::MAX);
}
