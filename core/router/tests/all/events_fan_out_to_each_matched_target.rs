// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED into the crate that owns it.
//!
//! What it held: one published event fanned out to SEVERAL targets of several rules —
//! EventBridge routes, Lambda is invoked, SNS is published to and fans the notification out to
//! its SQS subscriber, and SQS holds what arrived — with the rule that every target of every
//! matched rule is dispatched INDEPENDENTLY, so each branch's own effect is observable for a
//! single `PutEvents`.
//!
//! Who holds it now: `services/service-com-amazonaws-eventbridge-awsevents/tests/all/`
//! `fan_out_to_each_matched_target.rs`, which is this suite with its rows, its four mounted
//! services and its far-end assertions unchanged — and with the two waits for a created function
//! to settle turned into poll loops. It needed no assembled router and no started binary: it
//! mounted the four services itself over one shared engine, which is exactly what the owning
//! crate's own test target does, and SNS, Amazon SQS and Lambda are already mounted beside
//! EventBridge there by the sibling suites of that directory.
//!
//! Why it moved: this crate's one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release. A suite the
//! owning crate can drive is reach this target does not have to spend, so what stays here is only
//! what needs the ASSEMBLED router or the STARTED binary to be answered at all.
//!
//! The file is left without items because the fixer tool set that wrote it can write a file but
//! not remove one, and the sibling headers that name this module as the fan-out multiplicity
//! suite still resolve to it. `automod` declares it as an empty module, which runs no test; the
//! next change able to delete a path should delete it.
