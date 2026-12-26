// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of a rule the OWNING crates pin.
//!
//! What it held — that a record a web ACL's logging configuration delivers into a CloudWatch
//! Logs log group is an INGESTION into that group, so every reader CloudWatch Logs offers over
//! it reports the same record however it is narrowed, paged or streamed — is pinned where each
//! half belongs: API Gateway's own crate drives the delivery of a web ACL's records about the
//! requests at a protected stage and what each record shows
//! (`tests/all/stage_web_acl_logging.rs`, `.../stage_web_acl_logging_destination_binding.rs`,
//! `.../stage_web_acl_logging_bucket_delivery.rs`), WAFv2's own crate the matrix of destination
//! kinds (`tests/all/logging_destination_delivery.rs`), and CloudWatch Logs' own crate the
//! readers themselves — an unnarrowed scan, a stream named or prefixed, a time range, a filter
//! pattern, a page and a stream's own events — over the events a group has taken
//! (`tests/all/filter_log_events.rs`, `.../filter_log_events_search_reporting.rs`,
//! `.../event_window_selection.rs`, `.../log_core_loop.rs`,
//! `.../log_event_ids_and_cursor_tokens.rs`). What this file added was those readers driven once
//! more over one WAF record, on the assembled router.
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
