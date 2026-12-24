// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of the CONSUMABLE-RESOURCE concurrency rule that the
//! sibling beside it drives over a superset of rows.
//!
//! What it held — **a consumable resource's `totalQuantity` bounds how many claimants run at
//! once and refuses none of them**: a job is admitted past `RUNNABLE` only while every resource
//! it names has what it claims available, it HOLDS that quantity while it runs (`inUseQuantity`
//! against `availableQuantity`), gives it back on reaching a terminal `JobStatus`, and a
//! `REPLENISHABLE` resource then offers its whole total again, so the claimants are SERIALISED
//! rather than rejected and the turns of two claimants of the one quantity never overlap — is
//! driven, over the SAME Fargate estate and the same services on one engine, by
//! [`crate::batch_consumable_resource_caps_running_fargate_jobs`], whose rows vary what this one
//! held fixed: the `totalQuantity` the resource holds, the `quantity` each job claims of it (so
//! one row admits one claimant at a time and another two of three), how many claimants contend,
//! whether the requirement names the resource by NAME or by its ARN, and the shape of the
//! program each claimant's container runs. The quantity's own accounting — the triple a
//! describe reports, the release a terminal status owes and the drain that follows it — is
//! driven beside it by the owning crate's `tests/all/consumable_resource_capacity.rs`,
//! `tests/all/consumable_resource_release.rs` and `tests/all/consumable_resource_drain.rs`. So
//! nothing it asserted is unasserted now.
//!
//! Why it is empty rather than gone: this crate's one integration-test target links every
//! service crate and every router suite, and the merge gate refuses a fix while that binary's
//! code reaches further than the x86-64 link limit — a binary that does not link blocks every
//! release. A second driving of one rule, over the same services as the suite that drives it
//! with more rows, is where that reach is bought most cheaply, exactly the trade the sibling
//! husks of this directory record. It asserts nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a path should delete it.
