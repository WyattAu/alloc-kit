# AGENTS.md

Allocation budgeting infrastructure: a counting global allocator, Budget guards, and the *.budget file format (roadmap M-5/M-6; ADR-0022 reserved the gate position).

## The contract
- Estate roadmap Part 3 (engineering-standards/docs/ROADMAP.md) governs this repo: L0/L1 leaf, tier-A lints, hot path with no panics/allocation/syscalls.
- Every crate ships src/oracle.rs (naive reference, never deleted), proptest differential tests, and an iai bench.
- loom tests for anything lock-free, behind cfg(loom).
- Do not weaken inherited lints; #[allow] needs a one-line justification.
