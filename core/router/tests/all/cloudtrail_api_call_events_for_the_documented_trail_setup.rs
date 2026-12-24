// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite whose rule the siblings beside it carry.
//!
//! What it held: the CloudTrail management-event fan-out for a trail wired up the way AWS
//! documents it — a single-Region trail logging no global-service events, its destination
//! bucket carrying the documented trail policy, its selectors configured by the trail's own
//! ARN rather than by its name — asserted over two serving services, two event names and the
//! per-service sinks each rule hands to.
//!
//! Its own rule statement is why it is the one to go: "HOW the trail was addressed and
//! written — by name or by ARN, homed in one Region or every one, with or without
//! global-service events, under whichever destination policy admits the delivery — decides
//! nothing about it". The channel itself is pinned by the siblings that suite named,
//! `all/cloudtrail_dynamodb_api_call_events` (the envelope fields a pattern may pin, in
//! process) and `all/cloudtrail_api_call_events_on_a_started_emulator` (the same channel on
//! the started binary), while `all/cloudtrail_api_call_events_by_region` spans the serving
//! services (one global, one regional), the event names two rules of one bus are told apart
//! by, the read/write class a selector admits and the call classes published at all, and
//! `all/cloudtrail_multi_region_trail_api_call_events` drives the trail's own S3 leg, the
//! log files landing under the key of each Region it logged. So no fact of the channel is
//! unasserted now; what is gone is a second driving of it under one more trail wiring.
//!
//! It is retired rather than kept because this crate's one integration-test target links
//! every service crate of the workspace, and its compiled code has to stay inside the link
//! budget the x86-64 release links under — which it had passed. A second driving of a rule
//! the suites beside it already pin, over an axis that rule states decides nothing, is the
//! coverage that costs that binary the most and buys the least.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change able to delete a file should delete it.
