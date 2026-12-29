// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of coverage that MOVED into `managed_ad_client_path`.
//!
//! What it held — the client path a directory's readiness is read through, and the write gated
//! behind the settled stage — is the rule `managed_ad_client_path` already pins. The one thing
//! it added that no suite covered, resolving the directory by its NAME through the PAGINATED
//! listing rather than by the id a create answered, moved there as a resolution dimension of
//! that suite's own table (`Resolution`, `adopted_by_name`), so the rule is pinned once rather
//! than in two places that would have to be kept in sync.
//!
//! What is left is this file, and only because the tool set that wrote it can write a file but
//! not remove one. `automod` declares it as an empty module, which runs no test; the next change
//! to touch this directory should delete it.
