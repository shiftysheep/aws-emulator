// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a scratch driving of a capacity-capped pair of Batch jobs, written
//! to measure where the wall clock of that workload goes and kept only because the fixer tool set
//! that wrote it can write a file but not remove one.
//!
//! What it measured is pinned as the rule it is by
//! [`crate::capacity_hold_outlasts_a_polling_clients_discovery`] and driven end to end by
//! [`crate::capacity_cap_serialises_two_jobs_for_a_watching_client`], so it asserts nothing, on
//! purpose. `automod` declares it as an empty module, which runs no test; the next change able to
//! delete a path should delete it.
