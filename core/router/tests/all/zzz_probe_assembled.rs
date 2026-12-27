// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a scratch driving of a capacity-capped pair of Batch jobs against
//! the emulator as `aws_emulator_router::build_router` ASSEMBLES it, used while the wall clock such
//! a pair costs a client polling at its own cadence was being measured.
//!
//! What it held is driven by
//! `services/service-com-amazonaws-batch-awsbatchv20160810/tests/all/capacity_cap_serialises_two_jobs_for_a_watching_client.rs`
//! over the services that crate's own test target mounts and over a table of published maximums,
//! reservations and declared waits — one service's rule, driven where that service's crate drives
//! it, which is also where this crate's one integration-test target does not pay for it: that
//! binary links every service crate and has to stay inside the link budget the merge gate measures.
//!
//! Why it is a file rather than nothing: the tool set that wrote it can write a file but not remove
//! one. `automod` declares it as an empty module, which runs no test; the next change able to
//! delete a path should delete it. It asserts nothing, on purpose.
