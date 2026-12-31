// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove what an `UpdateStack` does to an AWS Batch resource a stack already created — the
//! properties the owning service's own update call takes applied in place with the resource's
//! identity kept, and the ones it has no member for replacing the resource and taking the old
//! one down in the cleanup phase — over the tables of properties, values, list lengths and
//! orders that rule generalises over, for a job queue, a service environment and a scheduling
//! policy.
//!
//! All of it now runs, test for test and row for row, in the crate that MAKES those calls:
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/batch_in_place_updates.rs`,
//! which already depends on AWS Batch to make them and mounts the same two services on one
//! engine there — so nothing it asserted is asserted anywhere less.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A suite that needs TWO services belongs in a test target that links two.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
