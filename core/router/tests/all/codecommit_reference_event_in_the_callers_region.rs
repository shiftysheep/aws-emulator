// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a started-binary driving of a chain its in-process siblings
//! already drive, kept because `automod` declares one module per `.rs` file under `tests/all/`
//! and this target refuses a file it cannot declare.
//!
//! What it held: an accepted CodeCommit write that moves a branch reference publishing one event
//! onto the default EventBridge bus — `source` `aws.codecommit`, `detail-type` `CodeCommit
//! Repository State Change`, the repository's ARN in `resources` — reaching the SQS target of a
//! rule, and a refused write moving no reference and publishing nothing, driven on the started
//! binary once per Region the calls were signed for.
//!
//! Who holds that chain now: the two siblings this file's own header named —
//! [`crate::codecommit_repository_state_change_on_a_started_emulator`] and
//! [`crate::codecommit_reference_event_reaches_a_client_pointed_at_the_emulator`] — which drive
//! the same publication and the same delivery, in the one Region their harness signs for.
//!
//! What is knowingly given up, stated plainly: the REGION axis of that chain, which only this
//! table varied (one wiring per signed Region, each with its own repository, queue and rule on one
//! running emulator). Nothing else it asserted is unasserted.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release, so no fix of
//! any kind can land while this binary is over. A started-binary suite is the most expensive
//! shape of suite in this directory, so it is where that reach is bought most cheaply, which is
//! exactly the trade the sibling husks of this directory already made. It asserts nothing, on
//! purpose; the next change that can delete a path should remove the file.
