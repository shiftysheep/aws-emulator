// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving, over the assembled router, of a rule its own crates
//! and a sibling suite of this directory already pin.
//!
//! What it held: an Application Load Balancer's target-health alarm reaching the Amazon SQS
//! target of the EventBridge rule a client wires to it, with the watched series — an ALB's
//! `UnHealthyHostCount` under the `TargetGroup` + `LoadBalancer` dimension pair — created
//! through ELBv2 and Amazon EC2 themselves, over rows differing in which dimension of the
//! envelope the matching rule filters on.
//!
//! Every half of it is pinned elsewhere, so nothing it asserted is unasserted now:
//!
//! * The RULE — that a change of a metric alarm's `StateValue` is published once onto the
//!   account's default EventBridge bus as `source` `aws.cloudwatch` / `detail-type`
//!   `CloudWatch Alarm State Change`, carrying the alarm's ARN in `resources` and the state it
//!   moved to inside `detail`, that a rule whose `EventPattern` matches that envelope delivers
//!   it to that rule's targets, and that until such a rule exists the same transitions are
//!   delivered nowhere — is pinned by the crate that owns the publication, in
//!   `services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/alarm_state_change_events.rs`
//!   and its neighbours `alarm_state_change_reaches_its_rule_target.rs`,
//!   `alarm_state_change_pattern_selectivity.rs` and `alarm_state_change_event_chain.rs`.
//! * The WHOLE-ASSEMBLED-EMULATOR axis — that the publication CloudWatch makes through the
//!   emulator's own callback is claimed, routed and delivered by whichever mounted model a
//!   client's `events`- and `sqs`-scoped calls reach when every service is mounted — is pinned
//!   by [`crate::alarm_state_change_reaches_its_queue_on_the_assembled_router`], which drives
//!   the same chain — the same bus, the same rule, the same Amazon SQS target and the same
//!   resource-based grant that target needs — on the same assembled router, and adds two axes
//!   this suite could not see: request signatures VERIFIED, and CloudWatch called over its
//!   `awsQuery` wire.
//! * The ELBv2 SERIES this suite's alarm watched — the `HealthyHostCount` /
//!   `UnHealthyHostCount` counts of a `(target group, load balancer)` pair — is pinned by the
//!   crate that publishes it, in
//!   `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/host_count_health_checks.rs`.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64
//! release refuses to link a binary whose code reaches further than the limit the merge gate
//! measures — a binary that does not link blocks every release. A suite whose rule is pinned by
//! the crate that owns it AND whose one extra axis a sibling of this directory already drives
//! is where that reach is bought most cheaply; this was also the longest-running test of the
//! workspace. The fixer tool set that wrote this can write a file but not remove one;
//! `automod` declares it as an empty module, which runs no test, and the next change able to
//! delete a path should delete it.
