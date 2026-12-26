// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it MOVED, in full, into the crate that owns the
//! route space it reads.
//!
//! What it held — ConnectCampaigns (2021-01-30) and ConnectCampaignsV2 (2024-04-23) sharing
//! one `aws.auth#sigv4` signing name and being told apart by their disjoint, model-derived
//! route spaces, so every route family of each version reaches exactly that version, a
//! campaign created through one version is absent from the other, and a path neither models
//! is refused only for want of a claimant — needs those TWO services and nothing else, so it
//! now runs in
//! `services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/api_version_route_space.rs`,
//! which mounts the other API version beside its own on one engine (that crate's
//! `common::router_with_the_other_api_version`) and drives every row this file drove,
//! including the two path-space constants and the root-path claim.
//!
//! It is retired here rather than kept because this crate's one integration-test target
//! links every service crate of the workspace and its compiled code has to stay inside the
//! link budget the merge gate measures: a suite whose services one crate can mount belongs
//! in that crate's own test binary. The move also drops the two fixed waits this file paid
//! for the onboarding job — the owning crate's fixture polls the job's reported status
//! instead.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change able to delete a path should delete it.
