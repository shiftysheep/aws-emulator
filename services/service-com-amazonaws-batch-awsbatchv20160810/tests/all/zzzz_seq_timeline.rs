// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a MEASUREMENT, kept because `automod` declares one module per
//! `.rs` file under `tests/all/` and the fixer tool set that wrote it can write a file but not
//! remove one.
//!
//! It drove the recorded three-child `SEQUENTIAL` array — children whose program states a wait of
//! fifteen seconds — on the Fargate estate [`crate::sequential_array_children_run_in_index_order`]
//! stands up, and reported, rather than asserted, the instants that chain is made of: the parent
//! reporting a terminal status a measured 25.2 s after the submit, each child `RUNNING` for the
//! span this emulator spends on the wait its program named, one span of handover between
//! consecutive children, and the children's log group already holding every one of their lines at
//! the instant the parent reported `SUCCEEDED`.
//!
//! That last reading is the one it was written for, and it is now a RULE rather than a
//! measurement: [`crate::array_output_is_whole_when_its_parent_settles`] asserts it over a table of
//! array sizes, program shapes and both array forms. The cost of the chain itself is asserted by
//! [`crate::sequential_array_output_is_searchable`] and
//! [`crate::sequential_array_chain_fits_a_clients_budget`], and what one child's reported window is
//! made of by [`crate::zz_timing_probe`].
//!
//! It asserts nothing, on purpose; the next change able to delete a path should delete it.
