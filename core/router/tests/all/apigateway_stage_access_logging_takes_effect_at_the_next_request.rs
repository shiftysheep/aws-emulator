// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of a rule the OWNING crate pins.
//!
//! What it held — that a stage's `accessLogSettings` decide the delivery of the requests served
//! AFTER they were put in place, so traffic from before a configuration arrived leaves nothing
//! at the destination it names and traffic after it leaves one record each, and that removing
//! the settings stops the delivery — is API Gateway's own control-plane rule over its own
//! records, driven row for row by that crate's `tests/all/stage_access_log_reconfiguration.rs`
//! beside `.../stage_access_logging.rs` and `.../stage_access_log_record_rendering.rs`, each
//! over the services it mounts itself and each reading the outcome back through CloudWatch
//! Logs' own reader. What this file added was the same rule driven again, on the assembled
//! router.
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
