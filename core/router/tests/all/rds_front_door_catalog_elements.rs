// SPDX-License-Identifier: CC0-1.0

//! MOVED — this file is intentionally empty. It carries no test; it stays declared only
//! because the crate's layout check refuses an undeclared file under `tests/all/`, and an
//! empty module compiles to nothing.
//!
//! The rule it used to carry — a record of the shared `rds` front door's published
//! engine-version and orderable-option catalogs carries, for the document engine, the
//! capability elements the recorded wire of such a read carries on every record — now lives in
//! the crates that own those catalogs:
//! `services/service-com-amazonaws-docdb-amazonrdsv19/tests/all/front_door_catalog_elements.rs`
//! for the document view's records and options, and
//! `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/front_door_capability_elements.rs`
//! for this view's, each over every published release and orderable class rather than the one
//! record this file read — and this target links every service crate, so its compiled code has
//! to stay inside the link budget.
//!
//! The content is gone rather than the file because this fixer's tool set can write a file
//! but not remove one; the next change to touch this directory should delete it.
