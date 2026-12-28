// SPDX-License-Identifier: CC0-1.0

//! A RELOCATED suite, intentionally empty: it drove services the OWNING crate's own test target
//! links, so it is read there instead.
//!
//! What it held — that `wafv2:DeleteWebACL` refuses a web ACL a CloudFront distribution still
//! names with the modelled `WAFAssociatedItemException` and deletes nothing, that the naming is
//! the distribution's own `DistributionConfig$WebACLId` however it got there, that the same
//! delete is served once no distribution names it and that a second delete then answers
//! `WAFNonexistentItemException` — now lives in CloudFront's own crate, at
//! `services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/tests/all/web_acl_delete_guard.rs`,
//! with the same rows and the same assertions. That crate takes WAFv2 as a normal dependency (its
//! edge asks this service for every web ACL decision), so its test target mounts both services on
//! one engine exactly as `core/router/src/lib.rs` mounts them, through the harness that suite's
//! siblings already use.
//!
//! Why it moved: this crate's one integration-test target links EVERY service crate of the
//! workspace, and its compiled code has to stay inside the link budget the merge gate enforces for
//! the x86-64 release — a binary that does not link blocks every release. A suite whose services
//! one service crate already mounts is where that reach is bought most cheaply, so it is bought
//! there. It asserts nothing here, on purpose, and is kept only because `automod` declares one
//! module per `.rs` file under `tests/all/` and this target refuses a file it cannot declare; the
//! next change to touch this directory should delete it.
