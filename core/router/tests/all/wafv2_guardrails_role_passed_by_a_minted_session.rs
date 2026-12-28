// SPDX-License-Identifier: CC0-1.0

//! A RELOCATED suite, intentionally empty: it drove services the OWNING crate's own test target
//! links, so it is read there instead.
//!
//! What it held — that a web ACL save whose rules configure the AI security managed rule group
//! with a `BedrockGuardrails` role asks WAF to act AS that role, which is `iam:PassRole` on the
//! ROLE, so a session the token service MINTED is served only where its own IAM documents allow
//! that action on every role the rules name, and is otherwise refused with the AWS-common
//! `AccessDeniedException` carrying IAM's sentence about the session ARN that service reported,
//! with nothing of the request applied — now lives in WAFv2's own crate, at
//! `services/service-com-amazonaws-wafv2-awswaf-20190729/tests/all/guardrails_role_passed_by_a_minted_session.rs`,
//! whose test target mounts IAM and the token service beside WAFv2 on one engine exactly as
//! `core/router/src/lib.rs` mounts them. The hand-over rule itself is driven there over
//! principals that crate writes directly as well (`tests/all/guardrails_role_pass_authorization.rs`).
//!
//! Why it moved: this crate's one integration-test target links EVERY service crate of the
//! workspace, and its compiled code has to stay inside the link budget the merge gate enforces
//! for the x86-64 release — a binary that does not link blocks every release. A suite whose
//! services one service crate already mounts is where that reach is bought most cheaply, so it
//! is bought there. It asserts nothing here, on purpose, and is kept only because `automod`
//! declares one module per `.rs` file under `tests/all/` and this target refuses a file it
//! cannot declare; the next change to touch this directory should delete it.
