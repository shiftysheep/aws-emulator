// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already mounts.
//!
//! It drove WHICH interfaces an EC2 describe selects when a load balancer's own ones sit in the
//! account's inventory beside interfaces it does not own — every documented filter of
//! `DescribeNetworkInterfaces` (`vpc-id`, `requester-id`, `interface-type`,
//! `requester-managed`, `subnet-id`, filters ANDed and one filter's values ORed) evaluated over
//! an inventory holding the caller's own interface and a second load balancer of another family
//! in another VPC, the private address each selected interface reports, and the release the
//! delete performs — over the same rows, which no other suite of this directory imports.
//!
//! All of it now runs, test for test and row for row, in the crate that owns the interfaces:
//! `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/own_interfaces_under_ec2_filters.rs`,
//! beside the relocated siblings that read the same two services together
//! (`mapped_address_in_subnet_range_over_ec2.rs`, `subnet_vpc_membership_over_ec2.rs`). That
//! test target mounts Amazon EC2 on one engine with this service — EC2 is one of the crate's own
//! dependencies, and `target_security_group_health_check::emulator_with_ec2` is the builder its
//! suites already share — so nothing it asserted is asserted anywhere less.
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
