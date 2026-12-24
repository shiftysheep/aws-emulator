// SPDX-License-Identifier: CC0-1.0

//! The two-member tagging rule for the Chime SDK Media Pipelines resource kinds is pinned in the
//! two crates that own its halves, not here:
//!
//! * the OWNER's half — which kinds that service mints, which of their ARNs are live, and the
//!   refusal it publishes for one it holds nothing under — in
//!   `service-com-amazonaws-chimesdkmediapipelines-chimesdkmediapipelinesservice`'s
//!   `tests/all/published_media_pipeline_resource_kinds.rs`, which reads the family's shared
//!   directory exactly as a sibling serving the call reads it;
//! * the SERVING member's half — that a published refusal is answered in the class, status, error
//!   shape, `Code` and sentence its owner published, on each of the three routes — in
//!   `service-com-amazonaws-chimesdkidentity-chimeidentityservice`'s
//!   `tests/all/owners_published_refusal.rs`, this family's declared owner of those routes for a
//!   request that names no family endpoint host.
//!
//! This binary links EVERY service crate and every suite beside this one, and it stands at the
//! link-size ceiling the merge gate enforces, so a suite is added here only for a rule neither
//! owning crate can pin on its own. This one can be pinned there, over the one shared directory
//! both halves read and write.
