// SPDX-License-Identifier: CC0-1.0

//! The `HealthStatus` an `ELB`-health-checked Auto Scaling group reports for an instance its
//! CLASSIC Load Balancer has failed — and the replacement that verdict calls for — is pinned,
//! over the same rows, by the crate that owns the rule:
//! `services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/tests/all/classic_load_balancer_instance_health.rs`.
//!
//! Why the suite moved rather than staying here: every service the rule needs — Auto Scaling,
//! Amazon EC2 and Elastic Load Balancing (Classic) — is mounted on one engine by that crate's
//! own harness, so nothing was lost by moving it, while THIS test target links every service
//! crate of the workspace and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures. A binary that does not link blocks every
//! release, and a suite whose services one service crate already mounts is where that reach is
//! bought most cheaply — the same reason the probes of this directory are husks
//! (`zz_batch_job_probe.rs` states it for its own).
