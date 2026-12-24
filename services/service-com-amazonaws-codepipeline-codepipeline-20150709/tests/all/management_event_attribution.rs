// SPDX-License-Identifier: CC0-1.0

//! Superseded suite, intentionally empty.
//!
//! It held the relocation of the two router suites that drove a manual-approval decision and
//! its per-caller attribution over CodePipeline, Amazon S3, IAM, STS and CloudTrail on one
//! engine. The same relocation landed first under
//! `tests/all/audited_approval_decisions.rs` (the decision, its refused replay and the read
//! beside them) and `tests/all/audited_approval_attribution.rs` (two reviewers, each decision
//! attributed to its own session), which hold one shared harness, so what was here would be a
//! second copy of both and is left without items rather than compiled twice.
