// SPDX-License-Identifier: CC0-1.0

//! A relocated-coverage husk, intentionally empty — the suite that drove every ARM of an
//! ElastiCache slow-log delivery from an in-VPC Lambda client.
//!
//! What it asserted was, by its own account, the COMPOSITION of two rules its siblings each
//! pin on their own, and both of those stay:
//!
//! * which arm of a delivery flow carries a record of a command — an active delivery, one
//!   being withdrawn, one asked for again — is the ElastiCache crate's own
//!   `tests/all/slow_log_delivery_into_the_log_group.rs`, over a session opened in this
//!   process, with the threshold and depth axes beside it in
//!   `tests/all/slow_log_delivery_only_where_configured.rs`;
//! * WHO one record of an active delivery names, which is the address Amazon EC2 holds for
//!   the interface Lambda stood up for the function, is
//!   `elasticache_slow_log_names_its_in_vpc_client.rs` and
//!   `elasticache_slow_log_client_for_every_attachment.rs`.
//!
//! Why it is empty rather than carrying its rows: this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to link a
//! binary whose code reaches further than the limit the merge gate measures — a binary that
//! does not link blocks every release. A suite that drives four services and a guest
//! interpreter through one composition of rules its neighbours already pin is the most
//! expensive shape of suite here for the coverage it adds, which is why the reach was bought
//! back from this one — the same trade the neighbouring husk
//! `elasticache_in_vpc_probe_vantage_point.rs` records.
