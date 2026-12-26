// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of a rule the OWNING crates pin.
//!
//! What it held — that two stages of one api, each naming its own log group, receive exactly
//! their own access-log records and none of each other's — is pinned where each half belongs:
//! API Gateway's own crate drives the per-stage destination and the record each stage writes
//! (`tests/all/stage_access_logging.rs`, `.../stage_access_log_record_rendering.rs`,
//! `.../stage_access_log_reconfiguration.rs`) over the services it mounts itself, and CloudWatch
//! Logs' own crate drives the isolation of one group's events from another's
//! (`tests/all/cmk_group_fan_out_isolation.rs`, `.../filter_log_events.rs`,
//! `.../log_core_loop.rs`). What this file added was the same pair driven again, on the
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
