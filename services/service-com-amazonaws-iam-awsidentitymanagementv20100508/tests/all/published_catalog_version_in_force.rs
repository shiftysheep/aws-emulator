// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a whole-catalog invariant that asserted nothing the
//! implementation could contradict.
//!
//! What it read — that `GetPolicy`'s `UpdateDate` is the `CreateDate` of the version its
//! `DefaultVersionId` names, and that the version so named resolves — is true by the
//! construction of the record every reader of a catalogued policy projects: one instant is
//! assigned into both members, and the record carries exactly the version its id names,
//! flagged as the default. So no catalog data could have failed it.
//!
//! The rule it meant to hold the catalog to is pinned where it CAN fail, against values
//! written out independently of the catalog:
//! `tests/all/published_version_stored_text.rs` (the version in force, its instant and its
//! stored text), `tests/all/published_policy_version_coverage.rs` and
//! `tests/all/published_policy_publication_facts.rs` (each policy's published id, version,
//! instants and description) and `tests/all/published_catalog_revision_data.rs` (the
//! revision-no-earlier-than-publication invariant over every entry).
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
