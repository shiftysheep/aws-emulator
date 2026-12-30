// SPDX-License-Identifier: CC0-1.0

//! Relocated leg, intentionally empty.
//!
//! It drove the documented bring-up of a graph DB cluster and its writer against the started
//! binary — a security group, a DB subnet group, `CreateDBCluster`, `CreateDBInstance`, then
//! `DescribeDBInstances` until the writer reports `available` — and bounded what that sequence
//! costs the client performing it.
//!
//! It needed no second service that the crate owning the lifecycle cannot reach, and this
//! crate's ONE integration-test target links every service crate, so its compiled code has to
//! stay inside the link budget. The rule and both of its bounds therefore live beside the
//! handler that owns them, in
//! `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/available_within_a_clients_first_reads.rs`:
//! the reads a client spends before the resource reports its terminal status, the wall clock
//! that convergence may take from the create, and the wall clock the control-plane calls ahead
//! of the wait may cost — over a table spanning the engines, the classes, the orders the creates
//! arrive in and the member counts.
//!
//! The started binary itself is still built, booted and served on every submit by the merge
//! gate's own boot-and-serve check.
