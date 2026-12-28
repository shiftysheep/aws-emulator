// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links.
//!
//! It read the rule that a CloudWatch alarm whose action names an Auto Scaling policy moves the
//! group's capacity — the transition executed, the `Action` history item recorded, the policy
//! performed inside the group's own bounds, and the three situations the receiving service
//! performs none of it in (a disabled policy, a group that has suspended `AlarmNotification`,
//! and a cooldown the last change left). That needs CloudWatch, Amazon EC2 Auto Scaling and
//! Amazon EC2 on one engine, and the crate that OWNS the policy mounts all three in its own
//! integration-test target, so the suite now lives there — over the same wire, the same table
//! and the same assertions — at
//! `services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/tests/all/alarm_action_executes_its_scaling_policy.rs`,
//! beside the sibling that drives the same hand-off from a published breach
//! (`metric_breach_drives_its_scaling_policy.rs`), with which it shares one harness.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that needs
//! no service this crate alone can assemble is that budget spent for nothing.
