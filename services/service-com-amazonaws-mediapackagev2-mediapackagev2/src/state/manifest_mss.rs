// SPDX-License-Identifier: CC0-1.0

//! The one setting MediaPackage applies to a Microsoft Smooth Streaming manifest
//! configuration that does not name it.
//!
//! The sibling of [`super::manifest_dash`]'s own applied settings, and the same CLASS of
//! rule: a member the create shape leaves optional is still reported on the stored
//! manifest, because the packager has to produce the manifest in SOME layout whether the
//! request chose one or not. The stored form is materialised ONCE, by the write
//! ([`super::stored_mss_manifest`]), so the create response, a later read and the list
//! projection all report the same concrete value.

/// The layout MediaPackage packages an MSS manifest in when its configuration names none.
///
/// `MssManifestLayout` declares `FULL` and `COMPACT`, and the member's doc states only what
/// the setting controls ("how the manifest is structured and presented to client players,
/// affecting compatibility with different MSS-compatible devices"), so the value comes from
/// the recorded service: it reports the full layout — the broadest device compatibility —
/// for a manifest whose create request named no layout.
pub const DEFAULT_MSS_MANIFEST_LAYOUT: &str = "FULL";

/// The layout a stored MSS manifest reports: the submitted one, or the one the service
/// applies to a manifest configuration that named none.
pub fn materialized_mss_manifest_layout(submitted: Option<String>) -> Option<String> {
    Some(submitted.unwrap_or_else(|| DEFAULT_MSS_MANIFEST_LAYOUT.to_string()))
}
