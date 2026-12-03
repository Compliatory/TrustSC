//! Host-only test harness for allocation claims made by governed crates. It holds no library
//! code: the checks are integration tests, kept out of `crates/` because observing allocations
//! needs a global allocator, and implementing one requires `unsafe` (ADR-003, "Allocation contract
//! by phase").
