// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite whose rule the siblings beside it carry.
//!
//! What it held: the management-event fan-out delivered to a sink that is ITSELF the resource
//! the recorded call acted on, beside one that is not — a rule whose target queue is the very
//! queue the audited call tagged, handed the envelope exactly as a rule pointing anywhere else
//! is.
//!
//! That is the rule the siblings it named already state: the rules that receive a published
//! event are decided by their PATTERNS alone, which
//! `all/cloudtrail_dynamodb_api_call_events` spans over the envelope fields a pattern may pin
//! (its own row reaching into `requestParameters`) and the call classes published at all,
//! `all/cloudtrail_api_call_events_by_region` over the serving services, the event names two
//! rules of one bus are told apart by and the bus of another Region that sees none of them,
//! and `all/cloudtrail_api_call_events_on_a_started_emulator` on the started binary over TLS.
//! A sink the call also acted on is not a fact of the match: the resource a record names
//! reaches no clause of a pattern unless that pattern names it, which the
//! `requestParameters` row of the first sibling and the table-naming rows of
//! `all/cloudtrail_multi_region_trail_api_call_events` drive from the other side.
//!
//! It is retired rather than kept because this crate's one integration-test target links
//! every service crate of the workspace, and its compiled code has to stay inside the link
//! budget the x86-64 release links under — which it had passed. A second driving of a rule
//! the suites beside it pin over wider tables is the coverage that costs that binary the most
//! and buys the least.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change able to delete a file should delete it.
