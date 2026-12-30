// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a single-service suite that MOVED.
//!
//! What it held — Amazon ElastiCache's presence inside the account's VPC, over three rules:
//! that each node of a cluster placed in a cache subnet group holds one service-managed
//! interface in one of that group's subnets, carrying the cluster's security groups and an
//! address of that subnet's block in the zone the node was created in, and gives it back when
//! the cluster is deleted; that a cache subnet group's membership and network types are
//! DERIVED from the subnets Amazon EC2 still holds; and that a taken group name is refused
//! before the request's subnets are resolved — needs Amazon EC2 beside Amazon ElastiCache and
//! nothing else: it mounted those two on a router of its own rather than the assembled one.
//! It moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-elasticache-amazonelasticachev9/tests/all/in_vpc_network_presence.rs`,
//! where those two services are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them — that crate holds Amazon EC2 as a dependency and its
//! own harness already mounts the pair — so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A suite that needs ONE service and its peer belongs in that service's own
//! test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
