// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already mounts.
//!
//! It read that a load balancer of a family whose load balancers are always governed by a
//! security group carries one from the moment it exists — a create naming no `SecurityGroups`
//! placed in the DEFAULT security group of the VPC its subnets are in, a create naming groups
//! carrying exactly those, a family that may carry none reporting no `SecurityGroups` member at
//! all, and a later `SetSecurityGroups` replacing what a create filled — over Elastic Load
//! Balancing and Amazon EC2 and nothing else, every row in two VPCs with their own default
//! groups.
//!
//! All of it now runs, test for test and row for row, in the crate that owns the load balancers:
//! `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/load_balancer_security_groups_over_ec2.rs`,
//! beside the relocated siblings that read the same two services together
//! (`own_interfaces_under_ec2_filters.rs`, `mapped_address_in_subnet_range_over_ec2.rs`,
//! `subnet_vpc_membership_over_ec2.rs`). That test target mounts Amazon EC2 on one engine with
//! this service — EC2 is one of the crate's own dependencies, and
//! `target_security_group_health_check::emulator_with_ec2` is the builder its suites already
//! share — so nothing it asserted is asserted anywhere less.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every service
//! crate of the workspace, and the x86-64 release refuses to link a binary whose code reaches
//! further than the limit the merge gate measures — a binary that does not link blocks every
//! release. A suite whose services another test target already mounts costs that budget nothing
//! there.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change able to delete a path should remove it.
