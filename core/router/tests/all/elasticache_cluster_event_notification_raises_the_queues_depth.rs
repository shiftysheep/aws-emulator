// SPDX-License-Identifier: CC0-1.0

//! A relocated-coverage husk, intentionally empty — the suite that read a subscribed queue's
//! DEPTH after a cache cluster's events were published to its notification topic.
//!
//! The rule stays pinned, both halves of it, by two siblings that read the same wiring:
//! `elasticache_cluster_event_alerting_path.rs` asserts that while a cluster's
//! `NotificationConfiguration` is `active` the subscribed queue's own
//! `ApproximateNumberOfMessages` reaches at least one and the message it gained is the SNS
//! envelope of that event, and that the `inactive` status suppresses the publish alone —
//! with a positive control, so an absence can never pass because the pipe was broken — while
//! `elasticache_cluster_event_reaches_its_subscribed_queue.rs` receives the deliveries over a
//! wider table of Regions, engines, node counts and queue grants. The depth read this suite
//! added is therefore asserted next door, over the same wiring.
//!
//! Why it is empty rather than carrying its rows: this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to link a binary
//! whose code reaches further than the limit the merge gate measures — a binary that does not
//! link blocks every release. A second reading of a rule a sibling pins over a wider table is
//! what goes first, as the neighbouring husk
//! `elasticache_cluster_events_on_a_started_emulator.rs` records for the same trade.
//!
//! The file is left in place because the fixer tool set that wrote it can write a file but not
//! remove one; `automod` declares it as an empty module, which runs no test.
