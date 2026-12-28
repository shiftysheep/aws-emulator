// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — what it read now lives in the crates that own the catalogs, kept because
//! `automod` declares one module per `.rs` file under `tests/all/` and this target refuses a
//! file it cannot declare.
//!
//! It read the four rules of ONE front door's published catalogs: that the event-category
//! table, the engine-version rows and the orderable options are the door's own whichever view
//! answers, that each record carries the capability elements the recorded wire carries with the
//! engine-fixed values the shared catalog holds, that the instance classes published for an
//! engine are that engine's own control-plane table's, and that every class that table
//! publishes is orderable and a cluster member created in it reads back in it.
//!
//! Each of those rules is read by the crates that own the catalogs, over tables of inputs:
//!
//! * the engine-version ROWS of the document engine — every release, the line and family it
//!   publishes, and the releases it can be upgraded to in place — by
//!   `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/document_engine_published_releases.rs`,
//!   which states them INDEPENDENTLY of the catalog the handlers answer from and holds BOTH
//!   views of this door to them: the view an SDK document client reaches under the shared `rds`
//!   key, and the document control plane's own view under the key that names it, mounted
//!   together on one engine — the cross-view rule this file carried;
//! * the capability ELEMENTS each engine-version record and each orderable option carries by
//!   `services/service-com-amazonaws-docdb-amazonrdsv19/tests/all/front_door_catalog_elements.rs`
//!   (over every published release and every orderable class of that view) and
//!   `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/front_door_capability_elements.rs`
//!   (over this view's);
//! * the instance CLASSES and their orderable options by
//!   `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/document_engine_orderable_option_catalog.rs`
//!   — every family crossed with the smallest and largest size it publishes, one step past each
//!   bound, both storage types and the capacity class — and the record a create of one answers
//!   with by `tests/all/document_engine_published_record.rs` beside it;
//! * the event-category TABLE by
//!   `services/service-com-amazonaws-docdb-amazonrdsv19/tests/all/static_reference_catalogs.rs`.
//!
//! Why it is empty: this one integration-test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! driving of rules the owning crates already read, over narrower tables than theirs, is where
//! that reach is bought most cheaply. The file is left without items because this fixer's tool
//! set can write a file but not remove one; the next change able to delete a file should delete
//! it.
