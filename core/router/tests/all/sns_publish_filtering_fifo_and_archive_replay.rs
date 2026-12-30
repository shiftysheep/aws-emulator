// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, over the mounted service set, of rules the
//! owning crate already pins over wider tables and observes on the same subscribed queue, kept
//! because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: what Amazon SNS does with a publish once a topic's configuration and a
//! subscription's filter policy have had their say, read on a subscribed Amazon SQS queue — a
//! message attribute naming a type the service does not define, the `Replayed` member a replayed
//! notification carries, the `cidr` operand's prefix bounds, `{"exists": …}` over both filtering
//! scopes, a body-scoped path through an array of objects, `FifoTopic` refused as a modification,
//! `MessageGroupId` forwarded only where the queue has a use for it, and a raised
//! `MaximumMessageSize` as the per-message and per-batch ceiling.
//!
//! Who holds those rules now, each over a wider table and each delivering to a real queue (the
//! SNS crate's own test target mounts Amazon SQS, Lambda, Firehose, Amazon S3, KMS, CloudWatch
//! Logs and STS beside SNS on one engine): `message_attribute_custom_type_labels` and
//! `number_attribute_cast_refusal` for the attribute-type sentence; `fifo_archive_replay` for the
//! replay envelope; `filter_policy_cidr_mask_bits` for the `cidr` operand; `filter_policy_operand_rules`,
//! `filter_policy_grammar_refusals` and `subscription_filter_policy_matching` for `exists` and the
//! body-scoped paths; `unsettable_topic_attribute_names` and `topic_attributes` for the topic type
//! a create fixes; `fifo_message_deduplication` and `fifo_pairing_and_subscribe_conflicts` for the
//! ordering members; `topic_publish_size_and_archive_metrics` and `sqs_delivery_message_size` for
//! the message-size ceiling; and `sqs_subscription_delivery` for the delivery each of them is read
//! on.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of rules a
//! sibling already pins over wider tables is where that reach is bought most cheaply. It asserts
//! nothing, on purpose.
