// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one driving of a metered topology its sibling owns, read at
//! granularities CloudWatch's own crate reads every series at.
//!
//! What it held: the canonical Application Load Balancer -> `awsvpc` Fargate Amazon ECS topology
//! converging on its own, and the `RequestCount` `Sum` and `TargetResponseTime` `SampleCount` of
//! the traffic a client then drove at the published address read back over windows covering it, at
//! every granularity and through both readers (`GetMetricStatistics` and `GetMetricData`).
//!
//! Every half of that is pinned where it belongs. The metered topology — the four crates mounted
//! on one engine, the convergence of the service and its registration, and the traffic a client
//! drives at the published address metered into `AWS/ApplicationELB` on the `LoadBalancer`
//! dimension naming it — is [`crate::alb_published_address_meters_its_ecs_traffic`], the sibling
//! this suite called for that mounting and whose rows span the addressing forms, the paths and the
//! request counts. That a read's `Period` decides only how the samples of a window are GROUPED,
//! so a `Sum` and a `SampleCount` over a covering window are the same totals at every granularity
//! and through either reader, is CLOUDWATCH's own arithmetic, pinned over far wider tables by the
//! crate that owns the store:
//! `services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/tests/all/period_grid_anchored_at_the_rounded_start.rs`,
//! `.../storage_resolution_read_granularity.rs`, `.../per_second_period_selection.rs`,
//! `.../metric_range_selection.rs` and `.../metric_read_rounded_start_membership.rs`, each of
//! which answers both readers from the one fold. So nothing this file asserted is unasserted now.
//!
//! Why the file is empty rather than absent: this crate's one integration-test target links every
//! service crate of the workspace and every suite of this directory, and the x86-64 release
//! refuses to link a binary whose code reaches further than the limit the merge gate measures — a
//! binary that does not link blocks every release. A further driving, through the heaviest harness
//! in this target, of rules a sibling and the owning crate already pin is where that reach is
//! bought most cheaply. The fixer tool set that wrote this can write a file but not remove one;
//! `automod` declares it as an empty module, which runs no test, and the next change able to
//! delete a path should delete it.
