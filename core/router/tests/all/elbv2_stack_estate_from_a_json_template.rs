// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a started-binary driving of rules an in-process sibling already
//! drives, kept because `automod` declares one module per `.rs` file under `tests/all/` and this
//! target refuses a file it cannot declare.
//!
//! What it held: the whole life of an Elastic Load Balancing v2 estate a CloudFormation stack
//! declares, on the started binary and declared the way a non-Rust SDK client declares it (a JSON
//! template with long-form intrinsics) — create, refused update rolling back onto the
//! configuration it never replaced, accepted update served, and teardown releasing the resources
//! so the published address stops accepting connections, each row ending in a terminal stack
//! status.
//!
//! Who holds those rules now: [`crate::elbv2_stack_update_drives_its_declared_estate`], which this
//! file's own header named as the suite that drives this estate and spans WHICH KIND of change a
//! stack makes, on a router assembled inside the test process.
//!
//! What is knowingly given up, stated plainly: the long-form JSON declaration of that estate and
//! its teardown row driven over a real socket. The emulator is still built, booted and served on
//! every submit by the merge gate's own boot-and-serve check.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release, so no fix of
//! any kind can land while this binary is over. A started-binary suite is the most expensive
//! shape of suite in this directory, so it is where that reach is bought most cheaply, which is
//! exactly the trade the sibling husks of this directory already made
//! (`elbv2_https_listener_on_a_started_emulator`, `elbv2_started_listener_response_headers`,
//! `elbv2_lambda_target_on_an_authenticating_router`). It asserts nothing, on purpose; the next
//! change that can delete a path should remove the file.
