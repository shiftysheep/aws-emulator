// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving of the CONSUMABLE-RESOURCE hold, whose faces its
//! sibling and the crates that own them drive over more rows.
//!
//! What it held — **a job holds the `quantity` its
//! `consumableResourceProperties.consumableResourceList` claims for as long as its container's
//! program declares work to do, so `DescribeConsumableResource` reports that quantity in use with
//! that much less available across SEVERAL reads of a client judging the hold, and every other
//! claimant of it is reported where a job waits to be placed for all of them** — is driven face by
//! face by what remains:
//!
//! * the quantity triple itself, the hold until the holder goes terminal, the release that admits
//!   the next claimant and the ordering that follows from it, on the SAME assembled fixture
//!   (Batch, Amazon ECS, Amazon VPC and CloudWatch Logs over one engine) and over a strict
//!   superset of this suite's rows — the `totalQuantity`, the `quantity` each job claims, how many
//!   claimants contend, the requirement naming the resource by name and by ARN, and all three
//!   spellings of a declared wait, where this suite varied two — by
//!   [`crate::batch_consumable_resource_caps_running_fargate_jobs`];
//! * the span one declared wait is HELD for, which is the only thing this suite added over that
//!   sibling, as the arithmetic it is: the Amazon ECS crate's `container_wait_ceiling.rs` pins
//!   that one named wait outlasts the reads a watching client judges a hold by, and the Batch
//!   crate's `capacity_hold_outlasts_a_polling_clients_discovery.rs` and
//!   `running_window_serves_the_clients_that_read_it.rs` pin the same reading against the client
//!   that has to FIND the hold at its own cadence before it can sample it at all — over the whole
//!   band such a program is written in rather than over two rows of it;
//! * the quantity a job of each status holds, and the reads that report it, by that crate's own
//!   `consumable_resource_capacity.rs`, `consumable_resource_release.rs` and
//!   `jobs_by_consumable_resource.rs`.
//!
//! So nothing it asserted is unasserted now.
//!
//! Why it is empty rather than gone: this crate's one integration-test target links every service
//! crate and every router suite, and the merge gate refuses a fix while that binary's code reaches
//! further than the x86-64 link limit — a binary that does not link blocks every release. A second
//! driving of a rule a sibling suite already drives on the same fixture with more rows is where
//! that reach is bought most cheaply, exactly the trade the sibling husks of this directory
//! record. It asserts nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change able to delete a path should delete it.
