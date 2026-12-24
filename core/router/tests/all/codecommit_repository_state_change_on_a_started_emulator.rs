// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule its
//! in-process twin pins, kept because `automod` declares one module per `.rs` file under
//! `tests/all/`.
//!
//! What it held: an accepted CodeCommit write that leaves a branch reference pointing somewhere
//! new publishes one envelope onto the account's default EventBridge bus as `source`
//! `aws.codecommit` / `detail-type` `CodeCommit Repository State Change`, naming the
//! repository's ARN in `resources` and, in `detail`, the class of the write, the reference and
//! the commit the write's own answer reported, while a call the service refuses moves no
//! reference and publishes nothing — driven against the built binary over TLS with signed calls,
//! from both addressings a client uses (AWS's own hosts, and this emulator's authority).
//!
//! Who holds that rule now:
//! [`crate::codecommit_reference_write_publishes_a_repository_state_change`], which pins it leg
//! for leg on a router assembled inside this test process.
//!
//! What is knowingly given up: the chain driven over real sockets against the started process.
//! The emulator is still built, booted and served on every submit by the merge gate's own
//! boot-and-serve check, and the started binary's own leg of the publication chain is still
//! driven by the started-binary suites that remain in this directory.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins, through the heaviest harness in this target (a suite that STARTS the
//! binary carries the largest body of all), is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change that can delete a path should remove it.
