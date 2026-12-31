// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a started-binary driving of a rule an in-process sibling already
//! spans, kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! What it held: a listener rule MOVED to another priority by a stack update, on the emulator a
//! client STARTS — a move onto a priority another rule of the same listener holds refused by
//! Elastic Load Balancing and rolled back onto the configuration it never replaced, and the
//! follow-up move onto a free priority applied in place and answered from at once, read over one
//! kept connection to the address the load balancer published.
//!
//! Who holds that rule now: the CloudFormation crate's own
//! `services/service-com-amazonaws-cloudformation-cloudformation/tests/all/elbv2_rule_priority_collision_update.rs`,
//! which this file's own header named as the sibling that spans the same rows — each published
//! bound of `RulePriority` and one no rule holds — on a router assembled inside the test process,
//! and `.../tests/all/elbv2_stack_replacement_and_deletion_protection.rs` for what the listener
//! then serves at the published address.
//!
//! What is knowingly given up, stated plainly: that sequence read over a real socket, as a run of
//! agreeing answers on one connection a stock client keeps, rather than dispatched to. The
//! emulator is still built, booted and served on every submit by the merge gate's own
//! boot-and-serve check.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release, so no fix of
//! any kind can land while this binary is over. A started-binary suite is the most expensive
//! shape of suite in this directory, so it is where that reach is bought most cheaply, which is
//! exactly the trade the sibling husks of this directory already made
//! (`elbv2_stack_estate_from_a_json_template`, `elbv2_stack_group_replacement_and_protected_delete`,
//! `elbv2_https_listener_on_a_started_emulator`). It asserts nothing, on purpose; the next change
//! that can delete a path should remove the file.
