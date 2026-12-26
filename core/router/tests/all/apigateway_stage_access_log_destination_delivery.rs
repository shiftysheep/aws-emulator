// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of a rule the OWNING crates pin.
//!
//! What it held — that every request a stage carrying `accessLogSettings` answers is written as
//! exactly ONE event into the log group its `destinationArn` names, readable back through each
//! of CloudWatch Logs' readers of that group, while a stage pointed at a name no group is held
//! under delivers nothing — is pinned where each half belongs: API Gateway's own crate drives
//! the rendering and the one-record-per-request delivery
//! (`tests/all/stage_access_logging.rs`, `.../stage_access_log_record_rendering.rs`), the
//! destination no group is held under (`.../stage_access_log_absent_destination.rs`,
//! `.../stage_access_log_denied_destination.rs`) and the account's role resolved inside the
//! request (`.../account_role_answered_within_the_request.rs`), each over the services it
//! mounts itself; and CloudWatch Logs' own crate drives the agreement of its readers over the
//! events a group has taken (`tests/all/filter_log_events.rs`, `.../log_core_loop.rs`,
//! `.../log_event_ids_and_cursor_tokens.rs`, `.../log_stream_removal.rs`). What this file added
//! was the same chain driven a third time, on the assembled router.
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
