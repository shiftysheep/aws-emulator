// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a relocated one, kept because `automod` declares one module per
//! `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove the filter-value vocabulary of Compute Optimizer's EC2 instance and Auto Scaling
//! group surface — `Filter$values` states its valid values per filter name AND per resource type
//! filtered, so a value outside the set the model declares for the surface being filtered is
//! refused by the reader and by the export of the same recommendations alike — over Compute
//! Optimizer and Amazon S3 mounted on one engine.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. The rule is this service's
//! own and the two services it needs are both dependencies of that service's crate, so the suite
//! now runs in the crate that owns the rule, at
//! `services/service-com-amazonaws-computeoptimizer-computeoptimizerservice/tests/all/filter_values_per_surface_on_the_assembled_emulator.rs`,
//! byte for byte the same assertions over the same two services on one engine.
