// SPDX-License-Identifier: CC0-1.0

//! EMPTY — this file carries no test, so nothing here runs.
//!
//! It briefly held an end-to-end table over `ListComplianceInquiryQueries` that restated what
//! `all/inquiry_query_history_source_handles.rs` already asserts: one `QuerySummary` per unit
//! of work the submitted content carries, never an empty page, every member the model
//! requires populated, and the whole collection reachable at every page size. That suite owns
//! the rule, so the rows are not kept twice; the attribution invariant the corpus has to hold
//! for those citations to mean anything is asserted in
//! `all/compliance_citation_locators.rs`.
//!
//! Its content is gone rather than the file because the tool set that wrote it can write a
//! file but not remove one — the same reason `all/zz_scratch_probe.rs` beside it is empty.
//! `automod` declares it as a module with no item, which runs no test; the next change able
//! to remove a path should delete both.
