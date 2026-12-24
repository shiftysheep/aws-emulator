// SPDX-License-Identifier: CC0-1.0

//! A relocated-coverage husk, intentionally empty — the suite that drove ElastiCache's two
//! teardown answers (a cache subnet group's delete, and the not-found wording of a cache
//! parameter group) over subnets Amazon EC2 had minted.
//!
//! Both rules stay pinned in the ElastiCache crate's own suites, which mount Amazon EC2 the
//! same way — that crate depends on the EC2 service crate and resolves subnets, security
//! groups and node interfaces through EC2's own store:
//!
//! * the delete of a named, non-default cache subnet group, the modelled
//!   `CacheSubnetGroupInUse` refusal while a cluster is placed in it, the delete succeeding
//!   once that cluster is gone and the name being free again, are
//!   `tests/all/cache_subnet_group_delete.rs`,
//!   `tests/all/orphaned_cache_subnet_group_teardown.rs` and
//!   `tests/all/cache_subnet_group_outlives_its_network.rs`, with the EC2 resolution itself in
//!   `tests/all/security_groups_resolve_against_ec2.rs`;
//! * the `CacheParameterGroupNotFound` sentence that names the group the REQUEST supplied is
//!   `tests/all/refusal_message_templates.rs` and `tests/all/refusal_message_fidelity.rs`, over
//!   tables of names, lengths and cases wider than this suite's.
//!
//! Why it is empty rather than carrying its rows: this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A suite whose rules a service crate pins with the same two
//! services mounted is what goes first, as the neighbouring husks record for the same trade.
//!
//! The file is left in place because the fixer tool set that wrote it can write a file but not
//! remove one; `automod` declares it as an empty module, which runs no test.
