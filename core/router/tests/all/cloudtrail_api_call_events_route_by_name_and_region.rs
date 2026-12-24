// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite whose halves the siblings beside it carry.
//!
//! What it held: which rule of which Region a CloudTrail-derived management event reaches,
//! driven against the STARTED binary over TLS — two rules of the leader Region differing only in
//! the `detail.eventName` they pin, one rule of a second Region naming both services, and the two
//! near misses of the Region split.
//!
//! Its own header named the halves and where they are pinned:
//! [`crate::cloudtrail_api_call_events_by_region`] spans the Region split in process — the
//! partition's leader Region for a global service, the serving Region for a regional one, with
//! the event-name discrimination of two rules of one bus and a rule of another Region seeing none
//! of it — [`crate::dynamodb_api_call_events_on_a_started_emulator`] drives that channel on the
//! started binary over TLS, and [`crate::events_queue_target_grant_forms`] the document that
//! admits the hand-over to a queue. What this suite added over them was one COMBINATION of those
//! halves: the regional service's delivery in a second Region on the started binary. So the rule
//! is asserted in full on both the in-process and the started assembly; what is gone is the
//! crossing of the two.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! x86-64 release links under — which it had passed. A started-emulator suite carries the whole
//! start-and-sign harness into that binary for each of its rows, so a combination of two halves
//! already pinned is the coverage that costs it the most.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change able to delete a file should delete it.
