// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of an IN-PROCESS driving of the report-export permission
//! differential on the assembled router, kept because `automod` declares one module per `.rs`
//! file under `tests/all/`.
//!
//! What it held: one build producing a run for two report groups that export into the same
//! bucket, whose service role may write one group's destination and not its twin's, settling with
//! its `UPLOAD_ARTIFACTS` phase FAILED, nothing under the withheld path and the granted twin's raw
//! data at its own.
//!
//! Who holds that rule now:
//! [`crate::codebuild_report_export_on_a_started_emulator`] drives the same differential against
//! the emulator a customer STARTS — the booted binary verifying every request's signature at its
//! own front door — which is the stricter axis and the one the recorded flow takes, and
//! `services/service-com-amazonaws-codebuild-codebuild-20161006/tests/all/`
//! `report_export_permission_differential.rs` drives the rule over the whole table of
//! arrangements of the grant in the owning crate, where that table belongs.
//!
//! Why this file is empty rather than a second copy: this target's one test binary links every
//! suite, so a rule driven here twice is paid for twice.
