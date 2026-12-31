// SPDX-License-Identifier: CC0-1.0

//! Intentionally EMPTY, and declared because `automod` declares one module per `.rs` file of
//! this directory. It carries no items, so it compiles to nothing and costs this target's link
//! budget nothing.
//!
//! What it held, while a fix was being traced: a probe of the CloudTrail management-event
//! fan-out of an AWS Cloud Map control-plane call on the STARTED binary. The rule it probed is
//! pinned in process by [`crate::cloudtrail_dynamodb_api_call_events`] (the channel and the
//! envelope fields a pattern may pin) and by
//! `services/service-com-amazonaws-servicediscovery-route53autonaming-v20170314/tests/all/`
//! `management_event_recording.rs` (what this service records of the calls it serves), so
//! nothing of it is unasserted. It is to be removed by any change that can delete a path.
