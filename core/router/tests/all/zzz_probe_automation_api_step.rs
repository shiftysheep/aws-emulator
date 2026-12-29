// SPDX-License-Identifier: CC0-1.0

//! Nothing: this module carries no suite, like `zzz_timing_probe.rs` and the other `zzz_…`
//! files beside it.
//!
//! It is where a MEASUREMENT of an Automation runbook whose steps are API calls stood — what the
//! assembled router carries such a run to, and how long each step of it takes — while the rule
//! behind it was settled and pinned by suites of the owning service crate instead
//! (`services/service-com-amazonaws-ssm-amazonssm/tests/all/automation_typed_outputs_feed_the_next_step.rs`
//! and `…/automation_report_runs_an_overdue_step.rs`, whose headers state that rule). The run
//! needs one service, so it belongs in that crate rather than in this target, and a suite here
//! may not assert an elapsed time. The file stays because `automod` declares one module per
//! `.rs` file under `tests/all/`, and this target refuses a file it cannot declare — it is to be
//! removed by any change that can delete a path.
