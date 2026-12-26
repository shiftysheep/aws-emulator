// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a driving of a rule the OWNING crates pin.
//!
//! What it held — that every CloudWatch Logs call API Gateway makes for a stage is made as the
//! account's CloudWatch role, so a policy in force on that role which denies the call on the
//! group it addresses stops the delivery while a sibling destination the deny does not cover
//! keeps receiving its own records, and the requests are answered either way — is pinned where
//! each half belongs: API Gateway's own crate drives the denied destination and the account role
//! it writes as (`tests/all/stage_access_log_denied_destination.rs`,
//! `.../account_logging_role.rs`, `.../account_role_answered_within_the_request.rs`) over the
//! services it mounts itself, and AWS IAM's own crate drives which resource each action is
//! judged against and what an explicit deny on it does. What this file added was the same chain
//! driven again, on the assembled router.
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
