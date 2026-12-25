// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per `.rs`
//! file under `tests/all/`.
//!
//! It drove a twenty-four child array job onto a capacity-capped Fargate queue and reported, from
//! the children's own recorded `startedAt`/`stoppedAt`, what each WAVE of them cost a client
//! polling the parent for a terminal status. The rule it measured — a job resting in `RUNNABLE`
//! because the capacity could not hold it is released at the INSTANT that capacity was published,
//! so a cap costs one placement per wave and no span of this service's clock — is pinned by
//! `state::placement`'s own
//! `a_job_resting_on_capacity_is_placed_at_the_instant_it_was_published`, and the waves themselves
//! by [`crate::wide_array_drains_under_its_capacity_cap`]. It asserts nothing, on purpose.
