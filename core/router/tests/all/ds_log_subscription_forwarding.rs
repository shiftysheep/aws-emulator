// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the DOMAIN CONTROLLER SECURITY LOG a subscribed directory forwards — each write
//! the Directory Service DATA plane performs producing one record in the subscribed
//! CloudWatch Logs group while the subscription exists, and none before it was created or
//! after it was deleted.
//!
//! It mounted the three services it needs (Directory Service, its data plane and CloudWatch
//! Logs) on one shared engine itself rather than through `build_router`, and all three are
//! reachable from the OWNING crate's own integration-test target, so it needed none of the
//! other service crates this crate's one integration-test target links, whose compiled code
//! has to stay inside the link budget the merge gate measures: a binary that does not link
//! blocks every release.
//!
//! The same rows now run, with their assertions unchanged, at
//! `services/service-com-amazonaws-directoryservice-directoryservice-20150416/tests/all/\
//! log_subscription_forwarded_writes.rs`, beside the sibling suite that varies the
//! destination's own grant. Nothing it asserted is unasserted now.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
