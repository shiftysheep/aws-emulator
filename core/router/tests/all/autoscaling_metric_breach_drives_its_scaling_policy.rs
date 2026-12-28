// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links.
//!
//! It read the rule that a PUBLISHED metric breach drives the Auto Scaling scaling policy an
//! alarm's action names — CloudWatch evaluating the series into `ALARM`, recording the `Action`
//! item and handing the transition to the service that owns the policy, which moves
//! `DesiredCapacity` and launches the Amazon EC2 instance that meets it. That needs CloudWatch,
//! Amazon EC2 Auto Scaling and Amazon EC2 on one engine, and the crate that OWNS the policy
//! mounts all three in its own integration-test target, so the suite now lives there, driven
//! over the same `awsQuery`/`ec2Query` wire and over the same table, at
//! `services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/tests/all/metric_breach_drives_its_scaling_policy.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that needs
//! no service this crate alone can assemble is that budget spent for nothing.
