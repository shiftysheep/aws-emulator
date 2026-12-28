// SPDX-License-Identifier: CC0-1.0

//! An EMPTY module — the husk of the ALB/OpenSearch stale-target DIAGNOSTIC that measured how
//! long each wait of that estate's lifecycle takes, kept because `automod` declares one module
//! per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held: the estate deployed on the started binary and a timeline of every wait a client
//! driving it is held at — the stack's own settle, the verdict the stale `ip` targets' health
//! checks reach, the drain their deregistration waits out and the teardown — written out as one
//! failure message. It measured; it asserted nothing.
//!
//! Who holds those waits now:
//! `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/\
//! a_polling_client_reaches_every_target_wait.rs`, which tables the two spans those waits are owed
//! over the configurations a client writes, and the suites
//! [`crate::cloudformation_monitored_alb_search_estate`] names for the estate's own legs.
//!
//! Why it is empty: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a measurement nothing asserts is reach spent on nothing.
//!
//! What is left is this file, and only because the tool set that wrote it can write a file but
//! not remove one; the next change to touch this directory should delete it.
