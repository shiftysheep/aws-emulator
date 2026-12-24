// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one whose rule the OWNING crate now drives, kept because
//! `automod` declares one module per `.rs` file under `tests/all/` and this target refuses a
//! file it cannot declare.
//!
//! What it drove: subnets created through Amazon EC2, one in each of three Availability Zones
//! and a second one in the first of them, and the create and the replacement naming two subnets
//! of one zone refused, over the whole router on a sized thread.
//!
//! It needed Elastic Load Balancing and Amazon EC2 and nothing else, so every row of it is now
//! driven over those two services, mounted on one engine by the crate that owns the load
//! balancers, at
//! `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/one_subnet_per_availability_zone_over_ec2.rs`
//! — beside that crate's table of the rule over what Amazon EC2 reports
//! (`all/subnet_availability_zones.rs`), which also reaches the cases a stood-up zone cannot (no
//! EC2 to ask, a subnet EC2 reports no zone for) and the wire path with no EC2 mounted. That
//! Elastic Load Balancing really RESOLVES the account's network against Amazon EC2 is also read
//! by [`crate::elbv2_network_resolution`], which stays and drives both services on one engine.
//!
//! It is relocated rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A driving that needs only services the owning crate's own test binary mounts
//! is where that reach is bought most cheaply. Nothing here is imported by another suite: the
//! siblings that name this file do so in prose only.
