// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a scratch reproduction, kept only because a file cannot be
//! deleted from here.
//!
//! It drove the recorded approval-rule-template wiring by hand against the binary a client
//! STARTS — the queue, the grant for `events.amazonaws.com`, the rule whose pattern nests a
//! `prefix` filter under `detail`, then the template create, the repository, the associate, the
//! disassociate and the associate refused for a repository that does not exist — to measure
//! WHICH of them a consumer is handed and when. What it found is that every envelope was on the
//! queue by the first receive after its call, so what the recorded consumer never got was not a
//! delivery but the `detail.event` the delivery carried.
//!
//! Who holds that rule now:
//! `services/service-com-amazonaws-codecommit-codecommit-20150413/tests/all/\
//! approval_rule_template_event_names.rs`, which pins the literal every change is published
//! under, and
//! `core/router/tests/all/codecommit_approval_rule_template_change_reaches_a_rule_queue.rs`,
//! which pins the whole envelope and its delivery over the mounted service set.
//!
//! `automod` declares it as an empty module, which runs no test; the next change able to delete
//! a file here should delete it.
