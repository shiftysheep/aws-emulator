// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a measurement, kept because `automod` declares one module per
//! `.rs` file under `tests/all/` and the fixer tool set that wrote it can write a file but not
//! remove one.
//!
//! It drove the twenty-four child array job of this crate's report in process — a shell program in
//! one driving and the contained Python interpreter in another — and reported the instants the
//! children's own records carry (`createdAt`, `startedAt`, `stoppedAt`) rather than asserting any
//! of them, to see what a client polling the parent for a terminal status waits through and where
//! that wall clock goes: three spans of this service's clock from the submit to the first wave
//! running, the run of each child's own program, one span of handover, and the parent settling at
//! the instant its last child ended.
//!
//! What those children PRODUCE is asserted by
//! [`crate::array_child_writes_what_its_own_run_composed`] and
//! [`crate::wide_array_fans_out_to_what_its_children_reserve`]; the waves by
//! [`crate::wide_array_drains_under_its_capacity_cap`]. It asserts nothing, on purpose; the next
//! change able to delete a path should delete it.
