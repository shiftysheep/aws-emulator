// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a whole-router driving of a rule its crate-local sibling pins
//! over a wider table.
//!
//! What it held: that a snapshot action is not finished when the API answers it, so Amazon EC2
//! publishes the OUTCOME of that action once per snapshot onto the account's default EventBridge
//! bus as `source` `aws.ec2` / `detail-type` `EBS Snapshot Notification`, naming the snapshot in
//! the envelope's `resources` and carrying the action, the `state` the snapshot settled in, the
//! `result`, the `cause` of a failure and the snapshot's source in the event `detail` — read off
//! the queue an EventBridge rule delivered it to.
//!
//! That rule stays asserted, over a table wider than the one here, in the crate that owns the
//! operations, with EventBridge and Amazon SQS mounted beside Amazon EC2 on one engine exactly as
//! `core/router/src/lib.rs` mounts them:
//! `services/service-com-amazonaws-ec2-amazonec2/tests/all/snapshot_notifications.rs` spans which
//! action started the snapshot (a single create, a multi-volume create, a copy), what it was made
//! from (a volume, a snapshot of this Region, a snapshot of another) and both outcomes, reading
//! every event off the queue a real rule on the real default bus delivered it to. That an
//! in-process publication addressed to the `events` key is claimed and routed by the right mounted
//! model with EVERY service mounted is one rule, and it is held by the whole-router event suites
//! that remain beside this one (`ec2_instance_state_changes_reach_their_own_rules`,
//! `ec2_notifications_are_routed_by_the_content_a_rule_scopes`,
//! `ec2_instance_state_change_transformed_delivery_and_dead_letters`).
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a further driving of
//! a rule a crate-local sibling pins over a wider table is the first thing to go — which is what
//! the husk beside it (`ec2_volume_attachment_calls_publish_no_notification`) records too.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change able to delete a file should delete it.
