// SPDX-License-Identifier: CC0-1.0

//! A relocated-coverage husk, intentionally empty — the suite that drove an Amazon ElastiCache
//! cache's SLOW LOG into the CloudWatch Logs group its `slow-log` `LogDeliveryConfiguration`
//! named.
//!
//! The rule stays pinned, over the same two services and the same one engine, in the ElastiCache
//! crate's own tests — which mount CloudWatch Logs beside this service exactly as
//! `core/router/src/lib.rs` does (`tests/all/harness.rs`, `Emulator::with_logs`), so a record that
//! never reached that store still cannot pass:
//!
//! * `tests/all/slow_log_delivery_into_the_log_group.rs`: what a configured delivery carries into
//!   the group, over both `LogFormat` values and the three arms a delivery is turned on, off and
//!   on again over, read back through `FilterLogEvents`;
//! * `tests/all/slow_log_delivery_only_where_configured.rs`: that a cache with no configuration,
//!   one configured for the other `LogType`, and one whose threshold no command reaches leave the
//!   group untouched, and that `slowlog-max-len` bounds what the log KEEPS and not what was
//!   delivered — the two axes this suite carried alone;
//! * `tests/all/slow_log_record_names_its_client.rs`: whose connection each delivered record is
//!   of, including a client of this machine's own socket dialling the published pair;
//! * `tests/all/cache_slow_log.rs` and `tests/all/cache_slowlog_command_surface.rs`: which
//!   commands the engine records, per node, at what threshold and depth, and what the `SLOWLOG`
//!   family answers about them.
//!
//! The one axis not re-driven is a replication-group MEMBER as the delivering cache: what such a
//! member's own engine records is pinned per node by `tests/all/cache_slowlog_command_surface.rs`,
//! and the delivery itself is one path every cache of this service takes.
//!
//! What is kept here instead is the suite only this crate can drive:
//! `elasticache_slow_log_names_its_in_vpc_client.rs`, where a Lambda function attached to the
//! cache's VPC issues the command and the record names the address Amazon EC2 holds for its
//! interface — four services, no one of which can stand in for another.
//!
//! Why it is empty rather than carrying its rows: this crate's one integration-test target links
//! every service crate of the workspace, and the x86-64 release refuses to link a binary whose
//! code reaches further than the limit the merge gate measures — a binary that does not link
//! blocks every release. A driving of a rule the owning crate pins over the same assembly is what
//! goes first, as the neighbouring husks record for the same trade.
//!
//! The file is left in place because the fixer tool set that wrote it can write a file but not
//! remove one; `automod` declares it as an empty module, which runs no test.
