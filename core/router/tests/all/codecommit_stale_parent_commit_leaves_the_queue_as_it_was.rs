// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — merged into the suites that already pin every rule
//! it read, over wider tables than the one sequence it drove.
//!
//! It walked ONE wiring through a branch-creating write, a fast-forward, a write refused for
//! a stale `parentCommitId` and an accepted write after it.
//! [`crate::codecommit_reference_write_publishes_a_repository_state_change`] reads which
//! envelope each accepted write class publishes — `referenceCreated`, `referenceUpdated` and
//! `referenceDeleted` — over every write face, and
//! [`crate::codecommit_refused_stale_parent_write_changes_nothing`] reads what a refused
//! write leaves over each face that names `parentCommitId`: the refusal's wording, the
//! unmoved branch, the untouched path, the envelope withheld and the accepted write after it.
//! The one reading only this suite carried — that the queue reports an
//! `ApproximateNumberOfMessages` of `0` after the refusal, from the queue's own side — moved
//! into that second suite, so no assertion was dropped.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
