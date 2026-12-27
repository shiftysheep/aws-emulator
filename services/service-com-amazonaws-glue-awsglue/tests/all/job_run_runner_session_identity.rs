// SPDX-License-Identifier: CC0-1.0

//! Superseded suite, intentionally empty.
//!
//! It held the two rows of the Glue job-runner session that the router-level suite
//! `core/router/tests/all/glue_job_run_role_session_principal.rs` was the only reader of — the
//! principal a run's own `sts:GetCallerIdentity` answers, and the re-grant that lets the same job
//! run to its end — written here while that suite was being taken out of the router's one
//! integration-test target. That suite was RELOCATED WHOLE into this crate instead, as
//! `tests/all/glue_job_run_role_session_principal.rs`, which drives every row it ever drove, so
//! a second copy of two of them would only be the same assertions run twice.
//!
//! The file is left without items rather than carrying a duplicate: `automod` declares every
//! `tests/all/<name>.rs` beside it, and an item-free module compiles to nothing.
