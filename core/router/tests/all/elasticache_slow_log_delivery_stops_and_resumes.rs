// SPDX-License-Identifier: CC0-1.0

//! A relocated-coverage husk, intentionally empty — the suite that drove a cache's slow-log
//! delivery being turned OFF and asked for AGAIN over one in-process RESP session.
//!
//! The rule stays pinned, on both sides of it:
//!
//! * the delivery itself, and the arms it is turned on, off and on again over, are the
//!   ElastiCache crate's own `tests/all/slow_log_delivery_into_the_log_group.rs` (both
//!   `LogFormat` values, all three arms, read back through CloudWatch Logs' own
//!   `FilterLogEvents`), beside `tests/all/slow_log_delivery_only_where_configured.rs` for the
//!   threshold and depth axes of the same rule;
//! * the STATUS each of those arms leaves behind, and its convergence on the service's own
//!   clock, is the ElastiCache crate's own
//!   `tests/all/log_delivery_join_terminal_answers.rs` and
//!   `tests/all/log_delivery_withdrawal_window.rs`, with what the engine records and what
//!   `SLOWLOG` reports in `tests/all/cache_slow_log.rs`.
//!
//! Why it is empty rather than carrying its rows: this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A second driving of a rule a sibling pins over a wider table is
//! what goes first, as the neighbouring husks record for the same trade.
//!
//! The file is left in place because the fixer tool set that wrote it can write a file but not
//! remove one; `automod` declares it as an empty module, which runs no test.
