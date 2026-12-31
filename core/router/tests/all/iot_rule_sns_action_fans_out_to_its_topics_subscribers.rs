// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED into the crate whose own test target mounts
//! every service it needs.
//!
//! What it held — an AWS IoT topic rule's `sns` action read at every SQS subscriber of the
//! action's target topic: what a rule's statement SELECTS is what the action publishes and what
//! it does not select is published nothing for, over the table of filter forms, projections,
//! conditions and payload forms that rule generalises over, and the one notification reaching
//! each subscriber whatever their number — now lives, assertion for assertion and row for row,
//! as
//! `services/service-com-amazonaws-iot-awsiotservice/tests/all/rule_sns_action_fans_out_to_its_topics_subscribers.rs`.
//!
//! It moved because the five services it mounts — the IoT control plane, the IoT data plane,
//! Amazon SNS, Amazon SQS and IAM — are all in THAT crate's own test closure: its
//! `topic_rule_sns_action` suite already mounts exactly those five on one engine, in the shape
//! `core/router/src/lib.rs` mounts them in, so the claim this file's header made (that only the
//! assembled target can see the hop) was not true of it. There the two shared readers it used
//! are the crate's own (`topic_rule_kinesis_action`'s percent encoder and XML reader, and
//! `data_endpoint_mqtt_transport`'s document comparison) instead of copies.
//!
//! Why the move matters here: this crate's one integration-test target links every service crate
//! and every suite beside this one, and its compiled code has to stay inside the size ceiling
//! the x86-64 release links under — a suite whose services the OWNING crate's test target
//! already mounts belongs in that crate's test binary, where it costs this one nothing.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
