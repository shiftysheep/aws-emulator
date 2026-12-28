// SPDX-License-Identifier: CC0-1.0

//! MOVED — this file is intentionally empty. It carries no test; it stays declared only
//! because the crate's layout check refuses an undeclared file under `tests/all/`, and an
//! empty module compiles to nothing.
//!
//! The rule it used to carry — `DescribeOrderableDBInstanceOptions` reports, for an engine
//! whose own control plane publishes an instance-class table, the classes THAT table names,
//! crossed with the storage types the engine is ordered with, and no class of a generation the
//! engine is not offered in — now lives in the crate that owns the catalog, as
//! `services/service-com-amazonaws-rds-amazonrdsv19/tests/all/document_engine_orderable_option_catalog.rs`,
//! together with the option-ordering and option-member rows the orderable-class suite used to
//! carry. They read the same report of the same door through that target's own harness, so one
//! copy serves them all and cannot drift — and this target links every service crate, so its
//! compiled code has to stay inside the link budget.
//!
//! The content is gone rather than the file because this fixer's tool set can write a file
//! but not remove one; the next change to touch this directory should delete it.
