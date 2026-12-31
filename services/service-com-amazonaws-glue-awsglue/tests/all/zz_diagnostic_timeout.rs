// SPDX-License-Identifier: CC0-1.0

//! Intentionally empty: the job-run lifecycle this file was opened for is driven by the two
//! suites beside it — `job_run_lifecycle_on_the_services_own_clock.rs`, which runs a started
//! run through to its terminal state on the service's own clock, and
//! `job_run_clock_read_under_the_store_lock.rs`, which pins the instant those transitions are
//! materialised at. Nothing is declared here, so this file compiles to no test.
