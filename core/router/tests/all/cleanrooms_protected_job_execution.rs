// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED, kept because `automod` declares one module
//! per `.rs` file under `tests/all/`.
//!
//! It read that a Clean Rooms protected JOB runs the PySpark analysis its template holds over
//! the data behind its associated configured tables, and that what the analysis returned lands
//! in the object store. Clean Rooms, Glue and Amazon S3 are the three services it mounted, and
//! the crate that owns the first carries the other two — and the contained Python engine the
//! analysis runs on — as its own dependencies, so its rows now live there, row for row,
//! assertion for assertion:
//! `services/service-com-amazonaws-cleanrooms-awsbastioncontrolplaneservicelambda/tests/all/cleanrooms_protected_job_execution.rs`.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than
//! the limit the merge gate measures — a binary that does not link blocks every release. A
//! suite whose services ONE crate already carries is code this binary pays for and nothing in
//! it needs, so it is where that reach is bought most cheaply. It asserts nothing, on purpose.
