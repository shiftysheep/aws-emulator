// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of a rule the OWNING crates pin.
//!
//! What it held — that the access-log event a stage delivers carries the instant it was
//! delivered, so a `FilterLogEvents` bounded by `startTime` reports exactly the records of the
//! requests served from that instant on, over a method a Lambda function ran — is pinned where
//! each half belongs: API Gateway's own crate drives the record a proxy-integration stage writes
//! and the `$context` it resolves (`tests/all/stage_proxy_access_log_context.rs`,
//! `.../stage_access_log_record_rendering.rs`, `.../stage_access_logging.rs`) over the services
//! it mounts itself, and CloudWatch Logs' own crate drives what a time-bounded read of a group
//! reports and that an event's own timestamp decides it
//! (`tests/all/event_window_selection.rs`, `.../event_ingestion_time_independence.rs`,
//! `.../filter_log_events.rs`). What this file added was those two driven together again, on the
//! assembled router.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate enforces for the x86-64 release: the binary was over that budget, and a second
//! driving of a rule the owning crate already pins is what gives way first — exactly as the
//! sibling [`crate::apigateway_token_authorizer_deny_and_access_log`] already did.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
